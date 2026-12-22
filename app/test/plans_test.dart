import 'package:axiom/host/proto.dart';
import 'package:axiom/host/session_model.dart';
import 'package:axiom/patterns/context_gauge.dart';
import 'package:axiom/patterns/usage.dart';
import 'package:axiom/shell/new_session.dart';
import 'package:axiom/shell/plans.dart';
import 'package:axiom/shell/settings.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/shell/start.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:axiom/ui/status.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' show Asked, settled;
import 'shot.dart';

const access = [Access.read, Access.ask, Access.work];
const claude = HarnessInfo(
  'claude',
  'Claude Code',
  program: '/opt/homebrew/bin/claude',
  access: access,
  accounts: 'claude-code',
  needsTrust: false,
  accountsNeedTrust: false,
  tellsLimits: true,
);
const codex = HarnessInfo(
  'codex',
  'Codex',
  program: '/opt/homebrew/bin/codex',
  access: access,
  tellsLimits: true,
);
const goose = HarnessInfo('goose', 'Goose', program: '/opt/homebrew/bin/goose', access: access);

/// A Tuesday, 12:10 where this runs.
final now = DateTime(2026, 11, 24, 12, 10);
int at(Duration d) => now.add(d).millisecondsSinceEpoch;
const hour = Duration(hours: 1), minute = Duration(minutes: 1);

PlanWindow hours(
  double? used, {
  Duration resets = const Duration(hours: 2, minutes: 10),
  Duration said = Duration.zero,
  bool reached = false,
}) => PlanWindow(
  'five_hour',
  '5 hours',
  kind: WindowKind.session,
  used: used,
  resetsAt: at(resets),
  minutes: 300,
  reached: reached,
  at: at(said),
);
PlanWindow week(double? used, {Duration resets = const Duration(days: 3)}) => PlanWindow(
  'seven_day',
  'week',
  kind: WindowKind.week,
  used: used,
  resetsAt: at(resets),
  minutes: 10080,
  at: at(Duration.zero),
);

Asked store(List<AccountLimits> plans) => Asked()
  ..harnesses = const [claude, codex, goose]
  ..connections = const [
    Connection('c_w', 'Work', 'claude-code', signIn: 'claude auth login'),
    Connection('c_k', 'Key', 'anthropic', secret: true),
  ]
  ..plans = plans;

void main() {
  setUp(() => EachMinute.clock = () => now);
  tearDown(() => EachMinute.clock = DateTime.now);

  Future<void> page(
    WidgetTester t,
    Widget w, {
    Size size = const Size(800, 900),
    AxTheme theme = const AxTheme(),
    double text = 1,
  }) async {
    final prefs = ValueNotifier(const Prefs());
    addTearDown(prefs.dispose);
    await mount(
      t,
      ColoredBox(
        color: theme.colors.canvas.fill,
        child: PrefsScope(prefs, child: w),
      ),
      size: size,
      theme: theme,
      textScale: text,
    );
    await settled(t);
  }

  test('a time is said as one says it now, and how long it is', () {
    for (final (d, want) in [
      (hour * 2 + minute * 10, '14:20'),
      (hour * 14, 'Wed 02:10'),
      (-hour * 24, 'Mon 12:10'),
      (hour * 24 * 9, '3 Dec'),
    ]) {
      expect(clockOf(at(d), now), want);
    }
    for (final (d, want) in [
      (Duration.zero, '1 min'),
      (const Duration(seconds: 61), '2 min'),
      (hour, '1 h'),
      (hour * 2 + minute * 10, '2 h 10 min'),
      (hour * 49, '2 d 1 h'),
      (hour * 48, '2 d'),
    ]) {
      expect(spanOf(d), want);
    }
  });

  test('the pace is said only where all of it is known, and is no more than arithmetic', () {
    // 170 of 300 minutes have gone.
    final lasts = paceOf(hours(.4), now)!;
    expect(lasts.share, closeTo(.4 * 300 / 170, 1e-9));
    expect(lasts.out, isNull);
    final out = paceOf(hours(.85), now)!;
    expect([out.share, out.out], [1, now.add(minute * 30)]);
    // It is of when it was said, and not of now.
    final before = paceOf(hours(.3, said: -hour), now)!;
    expect(before.share, closeTo(.3 * 300 / 110, 1e-9));
    for (final w in [
      hours(null),
      hours(0),
      hours(1),
      hours(.5, reached: true),
      // Hardly begun; longer to go than it is long; over.
      hours(.5, resets: const Duration(minutes: 290)),
      hours(.5, resets: hour * 9),
      hours(.5, resets: -hour),
      PlanWindow('a', 'a', used: .5, resetsAt: at(hour), at: at(Duration.zero)),
      PlanWindow('a', 'a', used: .5, minutes: 300, at: at(Duration.zero)),
      // It would have been used up before now, and that was not said.
      hours(.9, resets: hour, said: -hour * 2),
    ]) {
      expect(paceOf(w, now), isNull, reason: '${w.used} ${w.resetsAt}');
    }
  });

  test('a window says what is known of it and no more', () {
    final w = windowOf(hours(.996, said: -minute * 7), now);
    expect([w.text, w.resets, w.provenance], ['99%', 'in 2 h 10 min (14:20)', Provenance.reported]);
    expect(w.note, isNot(contains('As of')));
    expect(windowOf(hours(.4, said: -minute * 11), now).note, startsWith('As of 11:59.'));
    expect(windowOf(hours(null), now).text, 'not said');
    expect(windowOf(hours(null, reached: true), now).text, 'reached');
    // What was used of it before it reset is not what is used of it now.
    final old = windowOf(hours(.9, resets: -hour), now);
    expect(
      [old.used, old.text, old.resets, old.provenance],
      [null, 'not known', null, Provenance.unknown],
    );
    expect(old.note, contains('reset at 11:10'));
    expect(
      [limitWords(at(hour)), limitWords(at(-hour)), limitWords(null)],
      ['limit, resets 13:10', 'limit, reset 11:10', 'has reached a limit'],
    );
  });

  final plans = [
    AccountLimits('claude', null, [hours(.62), week(.41)]),
    AccountLimits('claude', 'c_w', [hours(.91, said: -minute * 25), week(.97, resets: hour * 30)]),
  ];

  for (final (name, c) in [('dark', AxColors.dark), ('light', AxColors.light)]) {
    testWidgets('each account with its windows, over the accounts, $name', (t) async {
      final s = store(plans);
      addTearDown(s.dispose);
      await page(
        t,
        AccountsPage(s, onDone: () {}),
        theme: AxTheme(colors: c),
      );
      expect(t.takeException(), isNull);
      await snap(t, 'plans-accounts-$name');
      expect(find.text('Plans'), findsOneWidget);
      expect(find.text('its own sign-in'), findsNWidgets(2));
      expect(find.byType(PlanWindows), findsNWidgets(2));
      // Codex has said nothing: that is said, and is not a level of nothing.
      expect(find.textContaining('has not said how much'), findsOneWidget);
      expect(find.text('0%'), findsNothing);
      // Goose has no plan to tell of.
      expect(
        t.getTopLeft(find.text('Plans')).dy,
        lessThan(t.getTopLeft(find.text('Work').last).dy),
      );
      expect(find.textContaining('As of 11:45.'), findsOneWidget);
    });

    testWidgets('over Accounts in the sidebar, and its accounts when opened, $name', (t) async {
      final s = store([
        ...plans,
        AccountLimits('codex', null, [hours(null, reached: true)]),
      ]);
      addTearDown(s.dispose);
      await page(
        t,
        Shell(s),
        size: const Size(1100, 700),
        theme: AxTheme(colors: c),
      );
      expect(t.takeException(), isNull);
      final keys = find.byType(UsageKey);
      expect(keys, findsNWidgets(2));
      expect(t.getTopLeft(keys.first).dy, lessThan(t.getTopLeft(find.text('Accounts')).dy));
      // The one that was used last is in the key; nothing left is said as that.
      expect(find.descendant(of: keys.first, matching: find.text('62%')), findsOneWidget);
      expect(find.descendant(of: keys.last, matching: find.text('reached')), findsOneWidget);
      await t.tap(find.bySemanticsLabel('Claude Code usage, Its own sign-in'));
      await settled(t);
      await snap(t, 'plans-sidebar-$name');
      expect(find.text('Work'), findsOneWidget);
      // They are read here; an account is chosen where an agent is spoken to.
      expect(find.bySemanticsLabel(RegExp('^Its own sign-in, plan')), findsNothing);
      await t.tap(find.bySemanticsLabel('Link another Claude Code account'));
      await settled(t);
      expect(find.byType(AccountsPage), findsOneWidget);
    });
  }

  testWidgets('with letters twice as large nothing is cut', (t) async {
    final s = store(plans);
    addTearDown(s.dispose);
    await page(t, AccountsPage(s, onDone: () {}), size: const Size(560, 1200), text: 2);
    expect(t.takeException(), isNull);
    await snap(t, 'plans-accounts-200');
    await page(t, Shell(s), size: const Size(1100, 700), text: 2);
    expect(t.takeException(), isNull);
    await t.tap(find.byType(UsageKey).first);
    await settled(t);
    expect(t.takeException(), isNull);
    await snap(t, 'plans-sidebar-200');
  });

  testWidgets('where nothing was said, nothing stands in the way', (t) async {
    final s = store(const []);
    addTearDown(s.dispose);
    await page(t, Shell(s), size: const Size(1100, 700));
    expect(find.byType(UsageKey), findsNothing);
    await page(
      t,
      ListenableBuilder(
        listenable: s,
        builder: (_, _) => SettingsPage(plans: PlansPart(s, known: true)),
      ),
    );
    expect(find.text('Plans'), findsNothing);
    s.plans = plans;
    // As when the host has answered.
    // ignore: invalid_use_of_protected_member, invalid_use_of_visible_for_testing_member
    s.notifyListeners();
    await t.pump();
    expect(find.text('Plans'), findsOneWidget);
    expect(find.text('Codex'), findsNothing, reason: 'it has said nothing');
    await snap(t, 'plans-settings');
  });

  testWidgets('it goes on with the time, and stops when nobody looks', (t) async {
    final s = store([
      AccountLimits('claude', null, [hours(.62, resets: minute * 2)]),
    ]);
    addTearDown(s.dispose);
    await page(t, PlansPart(s));
    expect(find.textContaining('resets in 2 min'), findsOneWidget);
    EachMinute.clock = () => now.add(minute * 3);
    await t.pump(const Duration(minutes: 1));
    expect(find.textContaining('It reset at 12:12'), findsOneWidget);
    // The timer goes with it: a test ends with none, or fails.
    await page(t, const SizedBox());
  });

  testWidgets('a person is warned before they begin on what is nearly spent', (t) async {
    final s = store(plans);
    addTearDown(s.dispose);
    Future<void> of(String harness, String? account) =>
        page(t, Center(child: PlanWarning(s, harness, account)), size: const Size(700, 200));
    await of('claude', null);
    expect(find.textContaining('plan'), findsNothing);
    await of('claude', 'c_w');
    // The tightest of them.
    const words = '97% of this account\'s plan is used (week). It resets in 1 d 6 h (Wed 18:10).';
    expect(find.text(words), findsOneWidget);
    s.plans = [
      AccountLimits('codex', null, [hours(null, reached: true)]),
    ];
    await of('codex', null);
    expect(find.textContaining('is reached (5 hours). It resets in 2 h 10 min'), findsOneWidget);
    // One that has reset since is no reason.
    s.plans = [
      AccountLimits('codex', null, [hours(1, reached: true, resets: -minute)]),
    ];
    await of('codex', null);
    expect(find.textContaining('plan'), findsNothing);
  });

  testWidgets('a warning is spoken once, and not again with every minute', (t) async {
    final s = store(plans);
    addTearDown(s.dispose);
    await page(t, Center(child: PlanWarning(s, 'claude', 'c_w')), size: const Size(700, 200));
    String said() => t.getSemantics(find.textContaining('plan is used')).label;
    final before = said();
    EachMinute.clock = () => now.add(minute * 7);
    await t.pump(const Duration(minutes: 1));
    expect(said(), before);
  });

  testWidgets('with letters twice as large each service still says its figure', (t) async {
    final s = store([
      ...plans,
      AccountLimits('codex', null, [hours(null, reached: true)]),
    ]);
    addTearDown(s.dispose);
    await page(t, Shell(s), size: const Size(1100, 700), text: 2);
    expect(t.takeException(), isNull);
    await snap(t, 'plans-keys-200');
    for (final words in ['62%', 'reached']) {
      final at = find.descendant(of: find.byType(UsageKey), matching: find.text(words));
      final line = t.renderObject<RenderParagraph>(
        find.descendant(of: at, matching: find.byType(RichText)),
      );
      expect(line.didExceedMaxLines, isFalse, reason: words);
      expect(line.size.width, closeTo(line.getMaxIntrinsicWidth(double.infinity), 1));
    }
    expect(find.byType(AxRing), findsOneWidget, reason: 'the level of what has one');
  });

  testWidgets('in the smallest window they are on the page of the accounts', (t) async {
    final s = store(plans);
    addTearDown(s.dispose);
    await page(t, Shell(s), size: const Size(760, 520), text: 2);
    await t.tap(find.bySemanticsLabel('Accounts'));
    await settled(t);
    expect(t.takeException(), isNull);
    await snap(t, 'plans-accounts-760-200');
    expect(find.byType(PlanWindows), findsWidgets);
  });

  testWidgets('a new session on a nearly spent account says so', (t) async {
    final s = store([
      AccountLimits('codex', null, [hours(.93)]),
    ]);
    addTearDown(s.dispose);
    final d = StartDraft(s)..harness = 'codex';
    addTearDown(d.dispose);
    await page(
      t,
      StartPage(d, onStarted: (_) {}, onAccounts: () {}),
      size: const Size(900, 600),
    );
    expect(find.textContaining('93% of this account\'s plan is used (5 hours)'), findsOneWidget);
    await snap(t, 'plans-start');
    // It is of the account that is chosen, and not of the program.
    s.plans = plans;
    d
      ..harness = 'claude'
      ..account = 'c_w'
      ..tell();
    await settled(t);
    expect(find.textContaining('97% of this account\'s plan is used (week)'), findsOneWidget);
  });

  Asked ended(LimitStop limit) {
    final s = store(plans);
    s.sessions = [
      SessionInfo.decode(const {
        'id': 's',
        'title': 'Cache',
        'workspace': '/w',
        'created': 1,
        'updated': 1,
        'last_seq': 6,
        'running': false,
      }),
    ];
    s.current = SessionModel('s')
      ..apply([
        const Event(1, 1, SessionCreated('Cache', '/w')),
        const Event(
          2,
          2,
          AgentAdded('a', 'Lead', Execution(harness: 'claude'), null, access: Access.work),
        ),
        const Event(3, 3, RunStarted('r', 'a')),
        const Event(4, 4, AgentContext('a', 84000, 200000, Known.reported)),
        Event(5, 5, RunEnded('r', Outcome.failed, 'You have hit your limit', limit: limit)),
        const Event(6, 6, AgentStateChanged('a', AgentPhase.failed)),
      ]);
    s.needs = [
      Waits(
        's',
        'Cache',
        'a',
        'Lead',
        '',
        '',
        'You have hit your limit',
        at(-minute),
        need: Need.limit,
        resetsAt: limit.resetsAt,
      ),
    ];
    addTearDown(s.dispose);
    return s;
  }

  testWidgets('an agent that stopped at a limit says when it goes on', (t) async {
    final s = ended(LimitStop(window: '5 hours', resetsAt: at(hour * 2 + minute * 10)));
    await page(t, Shell(s), size: const Size(1100, 700));
    expect(t.takeException(), isNull);
    await snap(t, 'plans-limit');
    expect(find.text('Plan limit reached (5 hours). Resets at 14:20.'), findsOneWidget);
    expect(find.textContaining('limit, resets 14:20', findRichText: true), findsOneWidget);
    expect(find.text('Plan limit reached'), findsOneWidget, reason: 'the agent\'s row');
    final g = t.widget<ContextGauge>(find.byType(ContextGauge)).view;
    expect([g.used, g.window, g.share], [84000, 200000, .42]);
    EachMinute.clock = () => now.add(hour * 3);
    await t.pump(const Duration(minutes: 1));
    // Nothing else has happened: the row goes with the time by itself.
    expect(find.textContaining('limit, reset 14:20', findRichText: true), findsOneWidget);
    expect(find.text('The plan\'s limit (5 hours) reset at 14:20. It can go on.'), findsOneWidget);
    // At work again, it is behind it.
    s.current!.apply(const [
      Event(7, 7, RunStarted('r2', 'a')),
      Event(8, 8, AgentStateChanged('a', AgentPhase.running)),
    ]);
    await settled(t);
    expect(find.byType(LimitLine), findsNothing);
  });

  testWidgets('what is not known of a limit is said as that', (t) async {
    await page(t, const LimitLine(LimitStop()), size: const Size(700, 100));
    expect(
      find.text('Plan limit reached. When it resets, its program has not said.'),
      findsOneWidget,
    );
    await page(t, const LimitLine(LimitStop(billing: true)), size: const Size(700, 100));
    expect(find.textContaining('cannot be billed'), findsOneWidget);
  });

  testWidgets('how much is in a context is said before its size is known', (t) async {
    const v = ContextView(share: null, used: 84000, provenance: Provenance.reported);
    await page(t, const Center(child: ContextGauge(v)), size: const Size(300, 100));
    expect(find.text('84k'), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp('^Context, 84k tokens, reported')), findsOneWidget);
    expect(find.byType(AxRing), findsNothing);
  });
}
