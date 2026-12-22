import 'package:axiom/host/deed.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' show Asked, key, settled, working;
import 'shot.dart';

/// What was allowed in a session, from the host's record (SI-23).
void main() {
  final at = DateTime(2026, 11, 30, 9, 5).millisecondsSinceEpoch;
  Deed deed(int seq, {String subject = 'cargo test', List<String> chain = const ['a']}) =>
      Deed(seq, at, chain, 'claude/Bash', subject, answered: true, containment: 'none');

  Future<Asked> shell(WidgetTester t, List<Deed> record) async {
    final s = Asked()
      ..current = working()
      ..connections = const [key]
      ..now = const Changes(
        repository: true,
        branch: 'topic',
        files: [Changed('a.rs', 'changed', digest: 'da')],
      )
      ..record = record;
    addTearDown(s.dispose);
    final prefs = ValueNotifier(const Prefs());
    addTearDown(prefs.dispose);
    await mount(t, PrefsScope(prefs, child: Shell(s)), size: const Size(1600, 900), dpr: 1);
    await settled(t);
    return s;
  }

  Future<void> press(WidgetTester t, Finder f) async {
    await t.ensureVisible(f);
    await settled(t);
    await t.tap(f);
    await settled(t);
  }

  test('why, as far as it is on record', () {
    Deed of(Map<String, Object?> more) => Deed.decode({
      'seq': 1,
      'at': 1,
      'chain': ['a'],
      'tool': 't',
      'subject': 's',
      'decision': 'ask',
      'rules': <String>[],
      'containment': 'axiom',
      ...more,
    });
    expect(
      of({
        'answered': ['q', 'd'],
      }).why,
      'You allowed it',
    );
    expect(of({}).why, 'You allowed the same before, for the session');
    expect(of({'decision': 'allow'}).why, 'Its access allows it');
    expect(
      of({
        'decision': 'allow',
        'rules': ['a person'],
      }).why,
      'Your own act',
    );
    expect(
      of({
        'decision': 'allow',
        'rules': ['r\u202E'],
      }).why,
      isNot(contains('\u202E')),
    );
    expect(of({}).held, 'in Axiom\'s sandbox');
    expect(of({'containment': 'none'}).held, 'not held back by a sandbox');
    expect(of({'containment': 'none', 'chain': <String>[]}).held, isNull);
  });

  testWidgets('asked for when it is opened, and each entry whole when it is pressed', (t) async {
    final s = await shell(t, [
      deed(3, subject: 'cargo test --workspace\nand a second line'),
      const Deed(2, 1, [], 'git', 'Commits a.rs', rules: ['a person'], asked: false),
    ]);
    expect(s.calls.where((c) => c.first == 'allowed'), isEmpty);
    await press(t, find.bySemanticsLabel('What was allowed'));
    expect(s.calls.where((c) => c.first == 'allowed').single, ['allowed', 's', null]);
    expect(find.text('You allowed it · Lead · 2026-11-30 09:05'), findsOneWidget);
    expect(find.textContaining('Your own act · You'), findsOneWidget);
    expect(find.text('Show earlier'), findsNothing);
    await press(t, find.textContaining('You allowed it · Lead'));
    expect(find.textContaining('and a second line'), findsWidgets);
    expect(
      find.text(
        'You allowed it, for Lead. It ran claude/Bash, not held back by a sandbox. '
        'Entry 3 of the record.',
      ),
      findsOneWidget,
    );
    await snap(t, 'allowed');
    // Opened again, it is looked at again.
    await press(t, find.bySemanticsLabel('What was allowed'));
    await press(t, find.bySemanticsLabel('What was allowed'));
    expect(s.calls.where((c) => c.first == 'allowed'), hasLength(2));
  });

  testWidgets('page by page', (t) async {
    final s = await shell(t, [for (var n = 60; n > 0; n--) deed(n, subject: 'run $n')]);
    await press(t, find.bySemanticsLabel('What was allowed'));
    expect(find.text('run 11', skipOffstage: false), findsOneWidget);
    expect(find.text('run 10', skipOffstage: false), findsNothing);
    await press(t, find.text('Show earlier', skipOffstage: false));
    expect(s.calls.last, ['allowed', 's', 11]);
    expect(find.text('run 1', skipOffstage: false), findsOneWidget);
    expect(find.text('Show earlier', skipOffstage: false), findsNothing);
  });

  testWidgets('nothing yet, and a host that does not answer', (t) async {
    final s = await shell(t, const []);
    await press(t, find.bySemanticsLabel('What was allowed'));
    expect(find.text('Nothing needed a word here yet.'), findsOneWidget);
    await press(t, find.bySemanticsLabel('What was allowed'));
    s
      ..failsAt = 'allowed'
      ..failure = const Failed(1, 'internal', 'the journal is away');
    await press(t, find.bySemanticsLabel('What was allowed'));
    expect(find.text('the journal is away'), findsOneWidget);
  });
}
