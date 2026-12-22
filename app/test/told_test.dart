import 'package:axiom/host/host_store.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/shell/awake.dart';
import 'package:axiom/shell/settings.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/shell/told.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'goes_on_test.dart' hide main;
import 'shot.dart';

/// Takes what the system would be asked to show. Nothing is ever shown by a test.
class Taken implements Notices {
  final log = <String>[];
  Allowed now = Allowed.yes, then = Allowed.yes;
  void Function(int)? pressed;
  @override
  Future<Allowed> allowed() async => now;
  @override
  Future<Allowed> ask() async {
    log.add('ask');
    return now = then;
  }

  @override
  void show(Note n) => log.add('${n.id} ${n.title}|${n.body}${n.sound ? '|sound' : ''}');
  @override
  void withdraw(int id) => log.add('-$id');
  @override
  void badge(int n) => log.add('badge $n');
  @override
  void raise() => log.add('raise');
  @override
  void listen(void Function(int id) f) => pressed = f;
  @override
  void stop() => pressed = null;

  List<String> take() {
    final all = [...log];
    log.clear();
    return all;
  }
}

const away = (attended: false, session: null, agent: null);
final noon = DateTime(2026, 12, 22, 12);

class Sleeps extends Host {
  Awake now = const Awake(StayAwake.never, Held.no);
  @override
  Future<Awake> awake() async => now;
  @override
  Future<Awake> stayAwake(StayAwake v) async {
    if (failure case final f?) throw f;
    return now = Awake(v, Held.unavailable, why: '/usr/bin/systemd-inhibit is not there');
  }
}

void main() {
  /// Looks one after another, and what each gives: `[seconds, needs, sight?, prefs?]`.
  List<String> looks(
    List<(double, List<Waits>)> all, {
    Prefs prefs = const Prefs(),
    Sight sight = away,
    bool seeded = true,
  }) {
    final g = Gate();
    final out = <String>[];
    if (seeded) {
      g.take(const [], now: noon, sight: away, prefs: prefs, folder: (_) => 'folder');
    }
    for (final (s, needs) in all) {
      final t = g.take(
        needs,
        now: noon.add(Duration(milliseconds: (s * 1000).round())),
        sight: sight,
        prefs: prefs,
        folder: (_) => 'folder',
      );
      out.add(
        [
          for (final id in t.withdraw) '-$id',
          for (final n in t.show) '${n.id} ${n.title}|${n.body}${n.sound ? '|sound' : ''}',
          '(${t.badge})',
        ].join(' '),
      );
    }
    return out;
  }

  group('who is told what', () {
    for (final (name, got, want) in [
      (
        'the first list is where it was, and no news',
        looks([
          (0, [w('Ada'), w('Ben', need: Need.failed)]),
          (9, [w('Ada'), w('Ben', need: Need.failed), w('Cleo', need: Need.cut)]),
        ], seeded: false),
        ['(2)', '0 Cleo was cut short|folder (3)'],
      ),
      (
        'each once, by name, and nothing of what is asked',
        looks([
          (0, [w('Ada')]),
          (3, [w('Ada')]),
          (6, [w('Ada', request: 'q2')]),
          (9, [w('Ada', need: Need.limit)]),
        ]),
        [
          '0 Ada asks|folder (1)',
          '(1)',
          '-0 1 Ada asks|folder (1)',
          '-1 2 Ada has reached a limit|folder (1)',
        ],
      ),
      (
        'what an agent wants to know, each question once',
        looks([
          (0, [w('Ada', need: Need.question, question: 'w1')]),
          (3, [w('Ada', need: Need.question, question: 'w1')]),
          (6, [w('Ada', need: Need.question, question: 'w2')]),
        ]),
        [
          '0 Ada wants to know something|folder (1)',
          '(1)',
          '-0 1 Ada wants to know something|folder (1)',
        ],
      ),
      (
        'the title only if its person says so',
        looks([
          (0, [w('Ada'), w('Ben', title: '')]),
        ], prefs: const Prefs(tellNames: true)),
        ['0 Ada asks|Rename the secret project 1 Ben asks|folder (2)'],
      ),
      (
        'what goes is taken back',
        looks([
          (0, [w('Ada'), w('Ben')]),
          (1, [w('Ben')]),
          (2, []),
        ]),
        ['0 Ada asks|folder 1 Ben asks|folder (2)', '-0 (1)', '-1 (0)'],
      ),
      (
        'an end is told only if that is wanted, and is no need',
        looks([
          (0, [w('Ada', need: Need.finished)]),
        ]),
        ['(0)'],
      ),
      (
        'with sound where that is chosen',
        looks([
          (0, [w('Ada', need: Need.finished), w('Ben')]),
        ], prefs: const Prefs(tellDone: Tell.sound)),
        ['0 Ada has finished|folder|sound 1 Ben asks|folder (1)'],
      ),
      (
        'off is off, the count too',
        looks([
          (0, [w('Ada')]),
        ], prefs: const Prefs(tellNeeds: Tell.off)),
        ['(0)'],
      ),
      (
        'who is looked at is not told of, the others are',
        looks(
          [
            (0, [w('Ada'), w('Ben')]),
            (5, [w('Ada'), w('Ben')]),
          ],
          sight: (attended: true, session: 's', agent: 'ada'),
        ),
        ['0 Ben asks|folder (2)', '(2)'],
      ),
      (
        'one that is on the screen of a window nobody looks at is',
        looks(
          [
            (0, [w('Ada')]),
          ],
          sight: (attended: false, session: 's', agent: 'ada'),
        ),
        ['0 Ada asks|folder (1)'],
      ),
      (
        'what is snoozed waits, and is told when it is back',
        looks([
          (0, [w('Ada', snoozed: true)]),
          (9, [w('Ada')]),
          (12, [w('Ada', snoozed: true)]),
          (15, [w('Ada')]),
        ]),
        ['(0)', '0 Ada asks|folder (1)', '-0 (0)', '1 Ada asks|folder (1)'],
      ),
      (
        'three are three',
        looks([
          (0, [w('Ada'), w('Ben')]),
          (1, [w('Ada'), w('Ben'), w('Cleo')]),
        ]),
        ['0 Ada asks|folder 1 Ben asks|folder (2)', '2 Cleo asks|folder (3)'],
      ),
      (
        'more within two seconds are one, which goes with the last of them',
        looks([
          (0, [w('Ada'), w('Ben')]),
          (1, [w('Ada'), w('Ben'), w('Cleo'), w('Dan')]),
          (2, [w('Ada'), w('Ben'), w('Cleo'), w('Dan'), w('Eve')]),
          (3, [w('Eve')]),
          (9, [w('Eve'), w('Fay')]),
          (10, [w('Fay')]),
        ], prefs: const Prefs(tellNeeds: Tell.sound)),
        [
          '0 Ada asks|folder|sound 1 Ben asks|folder|sound (2)',
          '-0 -1 3 4 agents need you||sound (4)',
          '3 5 agents need you| (5)',
          '(1)',
          '4 Fay asks|folder|sound (2)',
          '-3 (1)',
        ],
      ),
      (
        'five at once are one from the start',
        looks([
          (0, [for (final a in 'Ada Ben Cleo Dan Eve'.split(' ')) w(a, need: Need.failed)]),
        ]),
        ['3 5 agents need you| (5)'],
      ),
    ]) {
      test(name, () => expect(got, want));
    }

    test('a name cannot hide or reorder what is said', () {
      final rlo = String.fromCharCode(0x202E);
      final t = looks([
        (0, [w('A${rlo}da\nb')]),
      ]);
      expect(t.single.contains(rlo) || t.single.contains('\n'), isFalse);
    });

    test('at most so many are remembered', () {
      final g = Gate();
      const p = Prefs(tellNeeds: Tell.quiet);
      g.take(const [], now: noon, sight: away, prefs: p, folder: (_) => '');
      for (var i = 0; i < 3 * Gate.most; i++) {
        g.take(
          [w('Ada', request: 'q$i')],
          now: noon.add(Duration(seconds: 3 * i)),
          sight: away,
          prefs: p,
          folder: (_) => '',
        );
      }
      expect(g.known, Gate.most);
      expect(g.shown, 1);
    });

    test('what still waits is not told again, however much comes and goes', () {
      final g = Gate();
      const p = Prefs(tellNeeds: Tell.quiet);
      List<Note> look(int i) => g
          .take(
            [w('Ada'), w('Ben', request: 'q$i')],
            now: noon.add(Duration(seconds: 3 * i)),
            sight: away,
            prefs: p,
            folder: (_) => '',
          )
          .show;
      look(0);
      final all = [for (var i = 1; i <= 2 * Gate.most; i++) ...look(i)];
      expect(all.where((n) => n.title.startsWith('Ada')), isEmpty);
      expect(g.known, Gate.most);
    });
  });

  group('the teller', () {
    test('follows the store, also over the host going away, and leads where it is asked', () {
      final h = Host()
        ..sessions = [
          SessionInfo.decode(const {
            'id': 's',
            'title': 'T',
            'workspace': '/home/me/project',
            'created': 1,
            'updated': 1,
            'last_seq': 1,
            'running': false,
          }),
        ];
      final n = Taken(), prefs = ValueNotifier(const Prefs()), gone = <String>[];
      h.phase = HostPhase.connected;
      final t = Teller(
        h,
        n,
        prefs,
        sight: () => away,
        onAnswer: (w) => gone.add('${w.session} ${w.agent}'),
        now: () => noon,
      );
      addTearDown(h.dispose);
      h.notifyListeners();
      expect(n.take(), isEmpty, reason: 'nothing is known yet');
      h.says([w('Ada')]);
      expect(n.take(), ['badge 1']);
      h.says([w('Ada'), w('Ben')]);
      expect(n.take(), ['0 Ben asks|project', 'badge 2']);
      h.notifyListeners();
      expect(n.take(), isEmpty, reason: 'the store tells of everything');
      n.pressed!(0);
      expect(
        [n.take(), gone],
        [
          ['raise'],
          ['s ben'],
        ],
      );
      n.pressed!(7);
      expect(
        [n.take(), gone.length],
        [
          ['raise'],
          1,
        ],
        reason: 'it has gone',
      );
      // What it says first when it is back is no news.
      h
        ..gone()
        ..back();
      expect(n.take(), isEmpty);
      h.says([w('Ada'), w('Cleo', need: Need.cut)]);
      expect(n.take(), ['-0']);
      h.says([w('Ada'), w('Cleo', need: Need.cut), w('Dan')]);
      expect(n.take(), ['1 Dan asks|project', 'badge 3']);
      // Turned off, the count goes; turned on, nothing old is told.
      prefs.value = const Prefs(tellNeeds: Tell.off);
      expect(n.take(), ['badge 0']);
      prefs.value = const Prefs();
      expect(n.take(), ['badge 3']);
      t.dispose();
      h.says(const []);
      expect([n.take(), n.pressed], [isEmpty, null]);
    });

    test('says to the window\'s own code what that knows', () async {
      TestWidgetsFlutterBinding.ensureInitialized();
      const channel = MethodChannel('axiom/told');
      final all = <String>[];
      final m = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      m.setMockMethodCallHandler(channel, (c) async {
        all.add('${c.method} ${c.arguments}');
        return c.method == 'allowed' ? 'unasked' : 'yes';
      });
      final s = SystemNotices();
      expect(await s.allowed(), Allowed.unasked);
      expect(await s.ask(), Allowed.yes);
      s
        ..show(const Note(3, 'Ada asks', 'project'))
        ..withdraw(3)
        ..badge(2)
        ..raise();
      await Future<void>.delayed(Duration.zero);
      expect(all, [
        'allowed null',
        'ask null',
        'show {id: 3, title: Ada asks, body: project, sound: false}',
        'withdraw 3',
        'badge 2',
        'raise null',
      ]);
      m.setMockMethodCallHandler(channel, null);
      expect(await s.allowed(), Allowed.none, reason: 'nothing there does it');
    });
  });

  testWidgets('the window tells the system, and a press leads to where it is asked', (t) async {
    addTearDown(() => t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed));
    final n = Taken(), s = Host()..current = cut();
    addTearDown(s.dispose);
    final prefs = ValueNotifier(const Prefs());
    addTearDown(prefs.dispose);
    await mount(t, PrefsScope(prefs, child: Shell(s, notices: n)), dpr: 1);
    s.says(const []);
    // On the screen of a window that is looked at.
    s.says([w('Lead')]);
    expect(n.take().where((x) => !x.startsWith('badge')), ['0 Lead asks|'], reason: 'not agent a');
    s.says([w('Lead'), w('A')]);
    expect(n.take(), ['badge 2'], reason: 'it is before its person');
    s.says([w('Lead')]);
    n.take();
    // Nothing is drawn while it is hidden, and it is told all the same.
    for (final l in [AppLifecycleState.inactive, AppLifecycleState.hidden]) {
      t.binding.handleAppLifecycleStateChanged(l);
    }
    s.says([w('Ada', session: 's2')]);
    expect(n.take(), ['-0', '1 Ada asks|']);
    n.pressed!(1);
    expect(
      [n.take(), s.calls],
      [
        ['raise'],
        [
          ['open', 's2'],
        ],
      ],
    );
  });

  testWidgets('the computer is kept awake if its person says so, and says why not', (t) async {
    final s = Sleeps(), p = ValueNotifier(const Prefs());
    addTearDown(s.dispose);
    addTearDown(p.dispose);
    await mount(
      t,
      PrefsScope(p, child: SettingsPage(awake: AwakeChoice(s))),
      size: const Size(760, 700),
      dpr: 1,
    );
    await settled(t);
    await t.tap(find.bySemanticsLabel('Keep the computer awake: Off'));
    await settled(t);
    await snap(t, 'settings-awake');
    await t.tap(find.text('While plugged in').last);
    await settled(t);
    expect(s.now.stay, StayAwake.plugged);
    expect(
      find.text('It could not be kept awake: /usr/bin/systemd-inhibit is not there'),
      findsOneWidget,
    );
    await snap(t, 'settings-awake-not');
    s.failure = const Failed(1, 'internal', 'the file cannot be written');
    await t.tap(find.bySemanticsLabel('Keep the computer awake: While plugged in'));
    await settled(t);
    await t.tap(find.text('Off').first);
    await settled(t);
    expect(find.text('the file cannot be written'), findsOneWidget);
  });

  for (final (name, allowed, prefs) in [
    ('settings-told', Allowed.yes, const Prefs()),
    ('settings-told-no', Allowed.no, const Prefs(tellDone: Tell.sound)),
    ('settings-told-unasked', Allowed.unasked, const Prefs()),
    ('settings-told-windows', Allowed.flashes, const Prefs()),
  ]) {
    testWidgets('the settings say what is told, and what the system lets be: $name', (t) async {
      final n = Taken()..now = allowed;
      final p = ValueNotifier(prefs);
      addTearDown(p.dispose);
      await mount(
        t,
        PrefsScope(p, child: SettingsPage(notices: n)),
        size: const Size(760, 1000),
        dpr: 1,
      );
      await settled(t);
      await snap(t, name);
      final words = switch (allowed) {
        Allowed.no => 'does not let Axiom',
        Allowed.unasked => 'until macOS has asked',
        Allowed.flashes => 'the taskbar flashes',
        _ => null,
      };
      if (words != null) expect(find.textContaining(words), findsOneWidget);
      expect(find.text('Name the session'), allowed == Allowed.flashes ? findsNothing : findsOne);
      if (allowed != Allowed.unasked) return;
      // Asked by the system only once its person has turned it on.
      await t.tap(find.bySemanticsLabel('When an agent needs you: Quiet'));
      await settled(t);
      await t.tap(find.text('Off').first);
      await settled(t);
      expect([n.take(), p.value.tellNeeds], [isEmpty, Tell.off]);
      await t.tap(find.bySemanticsLabel('When an agent has finished: Off'));
      await settled(t);
      await t.tap(find.text('With sound').last);
      await settled(t);
      expect(
        [n.take(), p.value.tellDone],
        [
          ['ask'],
          Tell.sound,
        ],
      );
      expect(find.textContaining('until macOS has asked'), findsNothing);
    });
  }
}
