import 'dart:async';

import 'package:axiom/host/proto.dart';
import 'package:axiom/shell/plans.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/shell/usage_page.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' show Asked, key, settled;
import 'shot.dart';

final noon = DateTime(2026, 12, 22, 12);

const _costs = [
  UsedCost(3.2, 'USD', paid: true),
  UsedCost(41.056, 'USD', known: Known.estimated),
  UsedCost(1.5, 'EUR'),
];

/// Answers with what a test gives, when it lets it.
class Used extends Asked {
  Used(this.sums) {
    connections = const [key];
  }
  final Map<UsedBy, UsedSum> sums;
  Object? broken;
  final waits = <Completer<void>>[];
  bool held = false;
  @override
  Future<UsedSum> used(DateTime from, DateTime to, UsedBy by, Duration offset) async {
    calls.add(['used', from, to, by]);
    if (held) {
      waits.add(Completer());
      await waits.last.future;
    }
    if (broken case final f?) throw f;
    return sums[by]!;
  }
}

final days = UsedSum(
  const UsedRow(
    input: 1204000,
    cacheRead: 18400000,
    cacheWrite: 902000,
    output: 211400,
    reasoning: 90000,
    known: Known.reported,
    costs: _costs,
    runs: 31,
    untold: 4,
    unpriced: 6,
  ),
  const [
    UsedRow(key: '2026-12-19', runs: 4, untold: 4, unpriced: 4),
    UsedRow(
      key: '2026-12-21',
      input: 900000,
      cacheRead: 14000000,
      cacheWrite: 700000,
      output: 180000,
      known: Known.reported,
      costs: _costs,
      runs: 20,
    ),
    UsedRow(
      key: '2026-12-22',
      input: 304000,
      cacheRead: 4400000,
      cacheWrite: 202000,
      output: 31400,
      known: Known.estimated,
      runs: 7,
      unpriced: 2,
    ),
  ],
);
final models = UsedSum(days.all, const [
  UsedRow(key: 'claude-opus-5-5', input: 1000, output: 999, known: Known.reported, runs: 1),
  UsedRow(key: 'gpt-6.1-sol', input: 0, output: 12, known: Known.reported),
  UsedRow(costs: [UsedCost(.004, 'a\nb\u202e')], runs: 2, untold: 2),
], more: 3);
final accounts = UsedSum(days.all, [
  UsedRow(key: key.id, harness: 'pi', input: 5, known: Known.reported, runs: 1),
  const UsedRow(key: 'gone', harness: 'pi', input: 4, known: Known.reported, runs: 1),
  const UsedRow(harness: 'claude', input: 3, known: Known.reported, runs: 1),
  const UsedRow(runs: 1, untold: 1, unpriced: 1),
]);
final sessions = UsedSum(days.all, const [
  UsedRow(key: 's', name: 'Mend\nthe parser', input: 5, known: Known.reported, runs: 1),
  UsedRow(input: 4, known: Known.reported),
]);
final all = {
  UsedBy.day: days,
  UsedBy.model: models,
  UsedBy.account: accounts,
  UsedBy.session: sessions,
};

void main() {
  Future<Used> page(
    WidgetTester t, {
    Map<UsedBy, UsedSum>? sums,
    void Function(Used)? first,
    AxTheme theme = const AxTheme(),
    Size size = const Size(760, 700),
    double words = 1,
  }) async {
    // The clock is the tests' to set.
    final was = EachMinute.clock;
    EachMinute.clock = () => noon;
    addTearDown(() => EachMinute.clock = was);
    final s = Used(sums ?? all);
    first?.call(s);
    addTearDown(s.dispose);
    await mount(
      t,
      Builder(
        builder: (context) =>
            ColoredBox(color: Ax.of(context).colors.canvas.fill, child: UsagePage(s)),
      ),
      size: size,
      dpr: 1,
      theme: theme,
      textScale: words,
    );
    await settled(t);
    return s;
  }

  Future<void> by(WidgetTester t, String was, String what) async {
    await t.tap(find.bySemanticsLabel('By: $was'));
    await settled(t);
    await t.tap(find.text(what).last);
    await settled(t);
  }

  test('tokens and costs in few figures', () {
    expect(
      [0, 999, 1000, 1250, 99990, 100000, 999999, 1000000, 18400000, 2100000000].map(tokensOf),
      ['0', '999', '1k', '1.2k', '99.9k', '100k', '999k', '1M', '18.4M', '2.1G'],
    );
    expect(costOf(const UsedCost(0, 'USD')), '0.00 USD');
    expect(costOf(const UsedCost(.004, 'USD', known: Known.unknown)), '<0.01 USD unconfirmed');
  });

  testWidgets('by day: the last first, what is not known said, currencies apart', (t) async {
    final handle = t.ensureSemantics();
    final s = await page(t);
    expect(s.calls.single, ['used', DateTime(2026, 11, 23), DateTime(2026, 12, 23), UsedBy.day]);
    final today = t.getTopLeft(find.text('Today')).dy;
    expect(today, lessThan(t.getTopLeft(find.text('Yesterday')).dy));
    expect(find.text('41.06 USD estimated\n1.50 EUR'), findsOneWidget);
    expect(find.text('What the API would have charged'), findsOneWidget);
    expect(find.text('Paid by use'), findsOneWidget);
    expect(find.textContaining('spent'), findsNothing);
    expect(
      find.text('Of 4 of 31 runs, nobody said the tokens. Of 6 of 31 runs, nobody said a cost.'),
      findsOneWidget,
    );
    expect(find.text('Tokens not known'), findsOneWidget);
    // The bars as text.
    expect(
      find.bySemanticsLabel(
        'Today. 4.9M tokens, estimated: 304k read, 4.4M from the cache, 202k into the cache, '
        '31.4k written. Cost not known. 7 runs',
      ),
      findsOneWidget,
    );
    await snap(t, 'usage-days');
    handle.dispose();
  });

  testWidgets('light, and with large words in a narrow window', (t) async {
    await page(t, theme: const AxTheme(colors: AxColors.light));
    await snap(t, 'usage-days-light');
    await page(t, size: const Size(420, 700), words: 1.6);
    expect(t.takeException(), isNull);
    await snap(t, 'usage-narrow');
  });

  testWidgets('by model, account and session, each by its name', (t) async {
    final s = await page(t);
    await by(t, 'Day', 'Model');
    expect(s.calls.last[3], UsedBy.model);
    expect(find.text('A model nobody named'), findsOneWidget);
    expect(find.text('And 3 more'), findsOneWidget);
    // Nothing of what a program calls its currency moves the line.
    expect(find.textContaining('\u202e'), findsNothing);
    await snap(t, 'usage-models');
    await by(t, 'Model', 'Account');
    expect(find.textContaining(key.name), findsOneWidget);
    expect(find.textContaining('An account that was removed'), findsOneWidget);
    expect(find.textContaining('its own sign-in'), findsOneWidget);
    expect(find.text('An account nobody named'), findsOneWidget);
    await snap(t, 'usage-accounts');
    await by(t, 'Account', 'Session');
    expect(find.text('Mend the parser'), findsOneWidget);
    expect(find.text('Sessions that were removed'), findsOneWidget);
  });

  testWidgets('what was asked for last is what is shown', (t) async {
    final s = await page(t, first: (s) => s.held = true);
    await by(t, 'Day', 'Model');
    expect(s.waits, hasLength(2));
    s.waits[1].complete();
    await settled(t);
    expect(find.text('A model nobody named'), findsOneWidget);
    s.waits[0].complete();
    await settled(t);
    expect(find.text('A model nobody named'), findsOneWidget);
  });

  testWidgets('nothing used, and a host that does not know the question', (t) async {
    await page(t, sums: {for (final b in UsedBy.values) b: const UsedSum(UsedRow(), [])});
    expect(find.text('Nothing was used in this time.'), findsOneWidget);
    await t.pumpWidget(const SizedBox());
    await page(t, first: (s) => s.broken = const Failed(1, 'bad_request', 'unknown call'));
    expect(find.text('unknown call'), findsOneWidget);
  });

  testWidgets('from the search and from Settings, and back', (t) async {
    final s = Used(all), prefs = ValueNotifier(const Prefs());
    addTearDown(s.dispose);
    addTearDown(prefs.dispose);
    await mount(t, PrefsScope(prefs, child: Shell(s)), size: const Size(1100, 760), dpr: 1);
    await settled(t);
    await t.sendKeyDownEvent(LogicalKeyboardKey.control);
    await t.sendKeyEvent(LogicalKeyboardKey.keyK);
    await t.sendKeyUpEvent(LogicalKeyboardKey.control);
    await settled(t);
    await t.enterText(find.byType(EditableText).last, 'usage');
    await settled(t);
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await settled(t);
    expect(find.byType(UsagePage), findsOneWidget);
    await snap(t, 'usage-window');
    await t.tap(find.bySemanticsLabel('Cancel'));
    await settled(t);
    expect(find.byType(UsagePage), findsNothing);
    await t.ensureVisible(find.text('Show usage'));
    await settled(t);
    await t.tap(find.text('Show usage'));
    await settled(t);
    expect(find.byType(UsagePage), findsOneWidget);
  });
}
