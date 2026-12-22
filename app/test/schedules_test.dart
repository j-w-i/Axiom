import 'dart:async';

import 'package:axiom/host/proto.dart';
import 'package:axiom/host/schedule.dart';
import 'package:axiom/shell/new_session.dart';
import 'package:axiom/shell/schedules.dart';
import 'package:axiom/shell/settings.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/ui/controls.dart';
import 'package:axiom/ui/editable.dart';
import 'package:axiom/ui/overlay.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' show Asked, dsh, key, settled, working, x;
import 'shot.dart';

/// Keeps schedules as the host does, as far as the page goes.
class Planned extends Asked {
  Object? refuses;

  /// What the host is waited for with.
  Completer<void>? held;
  Future<void> _done(List<Object?> call) async {
    calls.add(call);
    await held?.future;
    if (refuses case final e?) throw e;
  }

  void plan(List<ScheduleInfo> all) {
    schedules = all;
    notifyListeners();
  }

  @override
  Future<void> loadSchedules() async {}
  @override
  Future<void> loadTexts() async {}
  @override
  Future<void> setSchedule(Schedule what, {String? id, bool on = true}) =>
      _done(['schedule', id, on, what.encode()]);
  @override
  Future<void> turnSchedule(String id, bool on) async {
    await _done(['turn', id, on]);
    schedules = [for (final k in schedules) k.id == id ? ScheduleInfo(id, k.what, on: on) : k];
    notifyListeners();
  }

  @override
  Future<String> runSchedule(String id) async {
    await _done(['run', id]);
    return 's_new';
  }

  @override
  Future<void> removeSchedule(String id) async {
    await _done(['remove schedule', id]);
    schedules = [...schedules.where((k) => k.id != id)];
    notifyListeners();
  }
}

/// A Tuesday.
final now = DateTime(2026, 12, 22, 11, 20);
int at(int day, int hour, [int minute = 0]) =>
    DateTime(2026, 12, day, hour, minute).millisecondsSinceEpoch;

final before = SessionInfo.decode(const {
  'id': 's',
  'title': 'Fix the cache',
  'workspace': '/w',
  'created': 1,
  'updated': 1,
  'last_seq': 1,
  'running': false,
});

Schedule what(String name, When when, {Access access = Access.ask, bool apart = false}) => Schedule(
  name: name,
  workspace: '/home/ada/axiom',
  execution: x,
  access: access,
  apart: apart,
  text: 'Look at what came in since yesterday.',
  when: when,
);

final review = ScheduleInfo(
  'k_1',
  what('Morning review', const OnDays(540, [1, 2, 3, 4, 5])),
  next: at(23, 9),
  past: [
    Turn(at(22, 9), Came.started, session: 's_1', agent: 'a_1'),
    Turn(at(21, 9), Came.started, session: 's_0', agent: 'a_0', outcome: Outcome.completed),
    Turn(
      at(18, 9),
      Came.started,
      began: at(18, 11, 5),
      session: 's_2',
      agent: 'a_2',
      outcome: Outcome.failed,
      words: 'billing: the limit is reached',
      before: 2,
    ),
  ],
);

void main() {
  Finder labelled(String l) => find.bySemanticsLabel(l);
  Finder field(String l) => find.descendant(
    of: find.byWidgetPredicate(
      (w) => w is AxField && w.label == l || w is AxEditable && w.label == l,
    ),
    matching: find.byType(EditableText),
  );
  Future<void> press(WidgetTester t, Finder f) async {
    await t.ensureVisible(f);
    await t.tap(f);
    await settled(t);
  }

  Future<Planned> page(
    WidgetTester t,
    List<ScheduleInfo> all, {
    ScheduleDraft? Function(Planned)? edit,
    AxTheme theme = const AxTheme(),
    void Function(Planned)? first,
    Size size = const Size(800, 700),
    double words = 1,
  }) async {
    final s = Planned()
      ..connections = const [key]
      ..schedules = all;
    first?.call(s);
    addTearDown(s.dispose);
    final prefs = ValueNotifier(const Prefs());
    addTearDown(prefs.dispose);
    final d = edit?.call(s);
    if (d != null) addTearDown(d.dispose);
    await mount(
      t,
      PrefsScope(
        prefs,
        child: Builder(
          builder: (context) => ColoredBox(
            color: Ax.of(context).colors.canvas.fill,
            child: d != null
                ? StartPage(
                    d,
                    onStarted: (id) => s.calls.add(['saved', id]),
                    onAccounts: () {},
                    onCancel: () => s.calls.add(['cancel']),
                  )
                : SchedulesPage(
                    s,
                    onNew: () => s.calls.add(['new']),
                    onEdit: (k) => s.calls.add(['edit', k.id]),
                    onOpen: (id) => s.calls.add(['open', id]),
                    now: () => now,
                  ),
          ),
        ),
      ),
      size: size,
      theme: theme,
      textScale: words,
    );
    await settled(t);
    return s;
  }

  test('times as one says them', () {
    expect(whenWords(const OnDays(540), now), 'Every day at 09:00');
    expect(whenWords(const OnDays(5, [6, 7]), now), 'Weekends at 00:05');
    expect(whenWords(const OnDays(540, [1, 4]), now), 'Mon, Thu at 09:00');
    expect(whenWords(const EveryMinutes(60), now), 'Every hour');
    expect(whenWords(const EveryMinutes(90), now), 'Every 90 minutes');
    expect(whenWords(const EveryMinutes(2880), now), 'Every 2 days');
    expect(whenWords(const OnceAt('2026-12-23', 540), now), 'Once, tomorrow at 09:00');
    expect(whenWords(const OnceAt('2027-01-04', 540), now), 'Once, Mon 4 Jan 2027 at 09:00');
    expect(momentWords(at(21, 23, 59), now), 'yesterday at 23:59');
    // What a host of later has is said to be unknown, and nothing breaks.
    expect(whenWords(When.decode(const {'kind': 'moon'}), now), contains('does not know'));
  });

  test('what came of it, in words', () {
    String words(Turn t, {bool asks = false}) => turnWords(t, now, asks: asks).$2;
    expect(words(review.past[0], asks: true), 'Waits for you since today at 09:00');
    expect(words(review.past[0]), 'At work since today at 09:00');
    expect(words(review.past[1]), 'Finished, begun yesterday at 09:00');
    expect(
      words(review.past[2]),
      'Failed, begun Fri 18 Dec at 09:00: billing: the limit is reached, 2 hours late, '
      '2 before it missed',
    );
    expect(
      words(Turn(at(22, 9), Came.skipped, before: 3)),
      endsWith('was not done, 3 before it too'),
    );
    expect(
      words(Turn(at(22, 1), Came.missed)),
      'Missed today at 01:00: Axiom was not running, or the computer slept',
    );
  });

  test('a time as it is written', () {
    for (final (s, m) in [
      ('09:00', 540),
      ('9', 540),
      (' 21.05 ', 1265),
      ('9 pm', 1260),
      ('12am', 0),
      ('12:30 p.m.', 750),
      ('24:00', null),
      ('9:7', null),
      ('13pm', null),
      ('', null),
      ('nine', null),
    ]) {
      expect(ScheduleDraft.minuteOf(s), m, reason: s);
    }
  });

  testWidgets('nothing yet: what it is for, and what it needs', (t) async {
    final s = await page(t, const []);
    expect(find.text('Nothing is scheduled'), findsOneWidget);
    expect(find.textContaining('asks you first'), findsOneWidget);
    expect(find.textContaining('Nothing starts while this computer sleeps'), findsOneWidget);
    await snap(t, 'schedules-none');
    await press(t, find.text('New schedule'));
    expect(s.calls, [
      ['new'],
    ]);
  });

  final all = [
    review,
    ScheduleInfo(
      'k_2',
      what('Dependencies', const EveryMinutes(480), access: Access.work, apart: true),
      on: false,
      stopped: 'It failed 3 times in a row.',
      past: [Turn(at(22, 8), Came.refused, words: 'goose is not in any of the folders')],
    ),
    ScheduleInfo(
      'k_3',
      what('Release notes', const OnceAt('2026-12-24', 990), access: Access.read),
      next: at(24, 16, 30),
    ),
    ScheduleInfo('k_4', what('Tidy up', const OnDays(1080, [7])), on: false),
  ];

  for (final (name, theme) in [
    ('dark', const AxTheme()),
    ('light', const AxTheme(colors: AxColors.light)),
  ]) {
    testWidgets('each says when, what came of it and the way there, $name', (t) async {
      final s = await page(
        t,
        all,
        theme: theme,
        first: (s) => s.needs = const [
          Waits('s_1', 'Morning review', 'a_1', 'Lead', 'q', 'asks to start', '', 1),
        ],
      );
      expect(find.text('Weekdays at 09:00, next tomorrow at 09:00'), findsOneWidget);
      expect(find.text('Opus 5.5 · Ask first · axiom'), findsNWidgets(2));
      expect(find.text('Turned off. It failed 3 times in a row.'), findsOneWidget);
      expect(find.text('Sun at 18:00, paused'), findsOneWidget);
      await snap(t, 'schedules-$name');
      await press(t, find.text('Earlier'));
      expect(find.textContaining('Finished, begun yesterday'), findsOneWidget);
      await snap(t, 'schedules-earlier-$name');
      await press(t, find.textContaining('Waits for you since'));
      expect(s.calls.last, ['open', 's_1']);
    });
  }

  testWidgets('paused, run, changed and removed', (t) async {
    final s = await page(t, [all[3], review]);
    await press(t, labelled('On: Tidy up'));
    expect(s.calls.last, ['turn', 'k_4', true]);
    await press(t, labelled('More of Tidy up'));
    await press(t, find.text('Run now'));
    expect(s.calls.last, ['run', 'k_4']);
    await press(t, labelled('More of Tidy up'));
    await press(t, find.text('Edit…'));
    expect(s.calls.last, ['edit', 'k_4']);
    // One that is at work is not started beside itself.
    await press(t, labelled('More of Morning review'));
    expect(find.text('its last one is not done'), findsOneWidget);
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await settled(t);
    // Removed after a second yes only.
    await press(t, labelled('More of Tidy up'));
    await press(t, find.text('Remove…'));
    expect(s.calls.last, ['edit', 'k_4']);
    await snap(t, 'schedules-remove');
    await press(t, find.text('Keep'));
    await press(t, labelled('More of Tidy up'));
    await press(t, find.text('Remove…'));
    await press(t, find.text('Remove'));
    expect(s.calls.last, ['remove schedule', 'k_4']);
    expect(find.text('Tidy up'), findsNothing);
    // What is refused is said.
    s.refuses = const Failed(1, 'bad_request', 'that time has passed');
    await press(t, labelled('On: Morning review'));
    expect(find.text('that time has passed'), findsOneWidget);
  });

  testWidgets('a new one is a conversation with a name and a time', (t) async {
    late ScheduleDraft d;
    final s = await page(
      t,
      const [],
      edit: (s) => d = ScheduleDraft(s, now: () => now),
      first: (s) => s.sessions = [before],
    );
    expect(find.text('What should be done, and when?'), findsOneWidget);
    await t.enterText(field('Task'), 'Look at what came in.');
    await settled(t);
    expect(find.text('Choose a model to save it.'), findsOneWidget);
    d.change(() => d.model.text = 'claude-opus-5-5');
    await settled(t);
    expect(find.text('Name it to save it.'), findsOneWidget);
    await t.enterText(field('Name'), 'Morning review');
    await settled(t);
    await snap(t, 'schedule-new-days');
    // Tuesday not, and Saturday.
    await press(t, labelled('Tuesday'));
    await press(t, labelled('Saturday'));
    await t.enterText(field('Time'), 'nine');
    await settled(t);
    expect(find.text('Write a time such as 09:00 to save it.'), findsOneWidget);
    final save = find.bySemanticsLabel(RegExp('^Save schedule'));
    await t.enterText(field('Time'), '8:30');
    await settled(t);
    await press(t, save);
    expect(s.calls.where((c) => c.first == 'schedule').single, [
      'schedule',
      null,
      true,
      {
        'name': 'Morning review',
        'workspace': '/w',
        'execution': {
          'harness': '',
          'provider': 'anthropic',
          'model': 'claude-opus-5-5',
          'connection': 'c1',
        },
        'access': 'ask',
        'text': 'Look at what came in.',
        'when': {
          'kind': 'daily',
          'minute': 510,
          'days': [1, 3, 4, 5, 6],
        },
      },
    ]);
    expect(s.calls.last, ['saved', '']);
    // Every so often.
    await press(t, find.text('Every'));
    await snap(t, 'schedule-new-every');
    await press(t, labelled('Every: 2 hours'));
    await press(t, find.text('30 minutes'));
    expect(d.when!.encode(), {'kind': 'every', 'minutes': 30});
    // Once: not at a time that has passed.
    await press(t, find.text('Once'));
    await press(t, labelled('Day: Tomorrow'));
    await press(t, find.descendant(of: find.byType(AxMenu<String>), matching: find.text('Today')));
    expect(find.text('Choose a later time to save it.'), findsOneWidget);
    await t.enterText(field('Time'), '5 pm');
    await settled(t);
    expect(d.when!.encode(), {'kind': 'once', 'day': '2026-12-22', 'minute': 1020});
    await snap(t, 'schedule-new-once');
    // What is refused is said, and nothing is lost.
    s.refuses = const Failed(1, 'bad_request', 'at most 32 schedules are kept');
    await press(t, save);
    expect(find.text('at most 32 schedules are kept'), findsOneWidget);
    expect(d.say.text, 'Look at what came in.');
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    expect(s.calls.last, ['cancel']);
  });

  testWidgets('one is changed as it was set, and a paused one stays so', (t) async {
    final paused = ScheduleInfo(
      'k_4',
      what('Tidy up', const OnDays(1080, [7]), access: Access.work, apart: true),
      on: false,
    );
    final s = await page(t, [paused], edit: (s) => ScheduleDraft(s, was: paused, now: () => now));
    expect(find.text('Edit the schedule'), findsOneWidget);
    await press(t, find.bySemanticsLabel(RegExp('^Save schedule')));
    final call = s.calls.where((c) => c.first == 'schedule').single;
    expect(call.sublist(1, 3), ['k_4', false]);
    // The harness that is chosen in Settings is not said: the host has it.
    expect(call[3], {
      ...paused.what.encode(),
      'execution': {...x.encode(), 'harness': ''},
    });
  });

  testWidgets('a paused one for a single time stays so until that has passed', (t) async {
    ScheduleInfo once(String day, {List<Turn> past = const []}) =>
        ScheduleInfo('k_5', what('Release notes', OnceAt(day, 990)), on: false, past: past);
    // It has been tried by hand, and is still to come.
    final paused = once('2026-12-24', past: [Turn(at(22, 10), Came.started, session: 's_1')]);
    await page(t, [paused]);
    expect(find.text('Once, Thu 24 Dec at 16:30, paused'), findsOneWidget);
    await page(t, [once('2026-12-21')]);
    expect(find.text('Once, yesterday at 16:30, over'), findsOneWidget);
    for (final (k, on) in [(paused, false), (once('2026-12-21'), true)]) {
      late ScheduleDraft d;
      final s = await page(t, [
        k,
      ], edit: (s) => d = ScheduleDraft(s, was: k, now: () => now)..day = '2026-12-28');
      await d.start(key, () => true);
      expect(s.calls.where((c) => c.first == 'schedule').single.sublist(1, 3), ['k_5', on]);
    }
  });

  testWidgets('what waits is in sight, also after later times were skipped', (t) async {
    final s = await page(
      t,
      [
        ScheduleInfo(
          'k_1',
          review.what,
          next: at(23, 9),
          past: [
            Turn(at(22, 9), Came.skipped, before: 1),
            Turn(at(18, 9), Came.started, session: 's_1'),
          ],
        ),
      ],
      first: (s) => s.needs = const [
        Waits('s_1', 'Morning review', 'a_1', 'Lead', 'q', 'asks to start', '', 1),
      ],
    );
    expect(find.textContaining('Skipped today'), findsOneWidget);
    await press(t, find.textContaining('Waits for you since Fri 18 Dec'));
    expect(s.calls.last, ['open', 's_1']);
    expect(find.text('Earlier'), findsNothing, reason: 'there is nothing more');
  });

  testWidgets('in a narrow window with large words nothing is cut off', (t) async {
    await page(
      t,
      const [],
      edit: (s) => ScheduleDraft(s, was: review, now: () => now),
      size: const Size(420, 760),
      words: 1.3,
    );
    await snap(t, 'schedule-narrow');
  });

  testWidgets('nor in the list of them', (t) async {
    await page(t, all, size: const Size(420, 900), words: 1.3);
    await snap(t, 'schedules-narrow');
  });

  Future<Planned> shell(WidgetTester t, List<ScheduleInfo> all) async {
    final s = Planned()
      ..connections = const [key]
      ..harnesses = const [dsh]
      ..current = working()
      ..sessions = [before]
      ..schedules = all;
    addTearDown(s.dispose);
    final prefs = ValueNotifier(const Prefs());
    addTearDown(prefs.dispose);
    await mount(t, PrefsScope(prefs, child: Shell(s)), size: const Size(1440, 900), dpr: 1);
    await settled(t);
    return s;
  }

  testWidgets('the sidebar has them once there is one', (t) async {
    final s = await shell(t, const []);
    expect(find.text('Schedules'), findsNothing);
    // From Settings before that.
    await press(t, find.text('Settings'));
    expect(find.byType(SettingsPage), findsOneWidget);
    await t.ensureVisible(labelled('Open'));
    await settled(t);
    await snap(t, 'schedules-settings');
    await press(t, labelled('Open'));
    expect(find.text('Nothing is scheduled'), findsOneWidget);
    await press(t, find.text('New schedule'));
    await t.enterText(field('Name'), 'Half written');
    // Escape goes back, and what was written is there again.
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await settled(t);
    expect(find.text('Nothing is scheduled'), findsOneWidget);
    await press(t, find.text('New schedule'));
    expect(t.widget<EditableText>(field('Name')).controller.text, 'Half written');
    await snap(t, 'schedules-shell-new');
    s.plan([review]);
    await settled(t);
    await press(t, find.text('Schedules').first);
    expect(find.text('Morning review'), findsOneWidget);
    await snap(t, 'schedules-shell');
    await press(t, labelled('More of Morning review'));
    await press(t, find.text('Edit…'));
    expect(find.text('Edit the schedule'), findsOneWidget);
    await press(t, find.bySemanticsLabel(RegExp('^Save schedule')));
    expect(find.byType(SchedulesPage), findsOneWidget);
    await press(t, find.textContaining('At work since'));
    expect(s.calls.last, ['open', 's_1']);
    expect(find.byType(SchedulesPage), findsNothing);
  });

  // No window is smaller (macos, windows, linux: the runners say so).
  for (final words in [1.0, 2.0]) {
    testWidgets('fits 760 by 520 with words at $words', (t) async {
      final s = Planned()
        ..connections = const [key]
        ..harnesses = const [dsh]
        ..current = working()
        ..sessions = [before]
        ..schedules = all;
      addTearDown(s.dispose);
      final prefs = ValueNotifier(const Prefs());
      addTearDown(prefs.dispose);
      Future<void> at(Size size, double words) async {
        await mount(
          t,
          PrefsScope(prefs, child: Shell(s)),
          size: size,
          dpr: 1,
          textScale: words,
        );
        await settled(t);
        expect(t.takeException(), isNull);
      }

      // Gone to where there is room, and then made small.
      const wide = Size(1440, 900), small = Size(760, 520);
      await at(wide, 1);
      await press(t, find.text('Schedules'));
      await at(small, words);
      expect(find.byType(SchedulesPage), findsOneWidget);
      await snap(t, 'schedules-small-$words');
      final earlier = find.widgetWithText(AxButton, 'Earlier');
      expect(t.getSize(earlier).height, greaterThanOrEqualTo(24 * words));
      await press(t, find.text('Earlier'));
      await press(t, labelled('More of Morning review'));
      await press(t, find.text('Remove…'));
      await t.ensureVisible(find.text('Keep'));
      await settled(t);
      expect(t.takeException(), isNull);
      await snap(t, 'schedules-small-remove-$words');
      await press(t, find.text('Keep'));
      await press(t, labelled('More of Morning review'));
      await press(t, find.text('Edit…'));
      for (final kind in ['On days', 'Every', 'Once']) {
        await press(t, find.text(kind));
        expect(t.takeException(), isNull, reason: kind);
        await t.ensureVisible(find.text(kind));
        await settled(t);
        await snap(t, 'schedule-small-$kind-$words');
      }
    });
  }

  testWidgets('one that is changed does not take the place of one that is written', (t) async {
    final s = await shell(t, [review]);
    await press(t, find.text('Schedules'));
    await press(t, find.text('New schedule'));
    await t.enterText(field('Name'), 'Half written');
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await settled(t);
    await press(t, labelled('More of Morning review'));
    await press(t, find.text('Edit…'));
    expect(t.widget<EditableText>(field('Name')).controller.text, 'Morning review');
    await press(t, find.bySemanticsLabel(RegExp('^Save schedule')));
    expect(s.calls.where((c) => c.first == 'schedule').single[1], 'k_1');
    await press(t, find.text('New schedule'));
    expect(t.widget<EditableText>(field('Name')).controller.text, 'Half written');
  });

  testWidgets('one that was saved after its page was left is not offered again', (t) async {
    final s = await shell(t, [review]);
    await press(t, find.text('Schedules'));
    await press(t, find.text('New schedule'));
    await t.enterText(field('Name'), 'Tidy up');
    await t.enterText(field('Task'), 'Look at what came in.');
    final d = t.widget<StartPage>(find.byType(StartPage)).draft;
    d.change(() => d.model.text = 'claude-opus-5-5');
    await settled(t);
    s.held = Completer();
    await press(t, find.bySemanticsLabel(RegExp('^Save schedule')));
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await settled(t);
    s.held!.complete();
    s.held = null;
    await settled(t);
    expect(s.calls.where((c) => c.first == 'schedule'), hasLength(1));
    await press(t, find.text('New schedule'));
    expect(t.widget<EditableText>(field('Name')).controller.text, '');
  });
}
