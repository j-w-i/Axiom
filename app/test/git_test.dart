import 'package:axiom/host/git.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/host/session_model.dart';
import 'package:axiom/shell/branches.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/ui/controls.dart';
import 'package:axiom/ui/editable.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' hide main;
import 'shot.dart';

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

/// The window with a session, and its panel shown over [now].
Future<Asked> changed(
  WidgetTester t,
  Changes now, {
  Size size = const Size(1179, 900),
  SessionModel? session,
  Prefs prefs = const Prefs(),
  void Function(Asked)? set,
}) async {
  final s = Asked()
    ..current = session ?? working()
    ..connections = const [key]
    ..now = now;
  set?.call(s);
  addTearDown(s.dispose);
  final p = ValueNotifier(prefs);
  addTearDown(p.dispose);
  await mount(t, PrefsScope(p, child: Shell(s)), size: size, dpr: 1);
  // Wide enough, it is there by itself.
  if (find.byType(BranchKey).evaluate().isEmpty) {
    await press(t, find.bySemanticsLabel(RegExp('^(Show|Hide) the panel')));
  }
  await settled(t);
  return s;
}

const cache = Changes(
  repository: true,
  branch: 'main',
  files: [Changed('lib/cache.dart', 'changed', digest: 'd1')],
  diff: '--- lib/cache.dart\n+++ lib/cache.dart\n@@ -4,2 +4,2 @@\n a\n-old\n+fresh\n',
  repositories: [''],
  shown: '',
  remote: 'origin',
  upstream: 'origin/main',
  ahead: 0,
  behind: 0,
  defaultBranch: 'main',
);

void main() {
  group('branches', () {
    final day = DateTime.now().millisecondsSinceEpoch ~/ 1000 - 26 * 3600;
    final some = [
      Branch('main', current: true, upstream: 'origin/main', at: day),
      Branch('fix/cache-forgets', at: day - 6 * 86400),
      Branch('origin/main', remote: true, at: day),
      Branch('origin/team/theirs', remote: true, at: day - 86400),
    ];

    testWidgets('are chosen, found and made where the branch is named', (t) async {
      final s = await changed(t, cache, set: (s) => s.branches = some);
      await press(t, find.bySemanticsLabel('Branch: main'));
      await settled(t);
      expect(find.text('fix/cache-forgets'), findsOneWidget);
      expect(find.text('origin/team/theirs'), findsOneWidget);
      // The remote's of one that is here is not another one; what is out cannot be chosen.
      expect(find.text('origin/main'), findsNothing);
      expect(find.text('is out'), findsOneWidget);
      await snap(t, 'branches');
      s.calls.clear();
      await press(t, find.text('origin/team/theirs'));
      expect(s.calls, [
        ['switch', 'origin/team/theirs', ''],
        ['changes', 's'],
      ]);
      expect(find.text('Topic is out.'), findsOneWidget);
      // By the keyboard alone: a word, and Enter.
      await press(t, find.bySemanticsLabel('Branch: main'));
      await t.enterText(field('Find a branch, or name a new one'), 'forgets');
      await settled(t);
      expect(find.text('origin/team/theirs'), findsNothing);
      s.calls.clear();
      await t.testTextInput.receiveAction(TextInputAction.done);
      await settled(t);
      expect(s.calls.first, ['switch', 'fix/cache-forgets', '']);
      // A name nobody has is a new one.
      await press(t, find.bySemanticsLabel('Branch: main'));
      await t.enterText(field('Find a branch, or name a new one'), 'mine/new');
      await settled(t);
      await snap(t, 'branches-new');
      s.calls.clear();
      await press(t, find.bySemanticsLabel('New branch mine/new'));
      expect(s.calls.first, ['switch', 'mine/new', 'new', '']);
      // The remote is asked, and nothing else is done.
      await press(t, find.bySemanticsLabel('Branch: main'));
      s.calls.clear();
      await press(t, find.bySemanticsLabel('Fetch'));
      expect(s.calls.map((c) => c.first), ['fetch', 'changes', 'branches']);
    });

    testWidgets('that would lose what is not committed say so, and where it can go', (t) async {
      final s = await changed(t, cache, set: (s) => s.branches = some);
      s
        ..failsAt = 'switch'
        ..failure = const Failed(
          1,
          'bad_request',
          'what is not committed in lib/cache.dart would be lost: commit it first, on a new branch '
              'if it does not belong here',
        );
      await press(t, find.bySemanticsLabel('Branch: main'));
      s.calls.clear();
      await press(t, find.text('fix/cache-forgets'));
      expect(find.textContaining('would be lost'), findsOneWidget);
      // What is shown is looked at again, also after a failure.
      expect(s.calls.last, ['changes', 's']);
      await snap(t, 'branches-refused');
      await press(t, find.text('Commit them on a new branch'));
      expect(t.widget<EditableText>(field('New branch')).focusNode.hasFocus, isTrue);
    });

    test('a name git would not take is not offered', () {
      for (final ok in ['topic', 'mine/new-1', 'v1.2', '_x']) {
        expect(branchName(ok), isTrue, reason: ok);
      }
      for (final no in [
        '',
        '-f',
        'a b',
        'a..b',
        'a/',
        'x.lock',
        'HEAD',
        'a//b',
        'a/.b',
        'é',
        '.a',
      ]) {
        expect(branchName(no), isFalse, reason: no);
      }
    });

    test('how long ago', () {
      final now = DateTime.fromMillisecondsSinceEpoch(2000000000000);
      expect(
        [
          for (final s in [0, 20, 90, 7200, 200000, 9000000, 90000000])
            ago(s == 0 ? 0 : 2000000000 - s, now),
        ],
        ['', 'now', '1 min', '2 h', '2 d', '3 mo', '2 y'],
      );
    });
  });

  testWidgets('a folder that only holds a repository: all is done in the one shown', (t) async {
    final s = await changed(
      t,
      const Changes(
        repository: true,
        branch: 'main',
        files: [Changed('a.txt', 'changed', digest: 'd1')],
        repositories: ['app'],
        shown: 'app',
        remote: 'origin',
        ahead: 1,
      ),
    );
    s.calls.clear();
    await press(t, find.bySemanticsLabel('Pull'));
    await press(t, find.bySemanticsLabel('Compare: since the last commit'));
    expect(s.calls, contains(equals(['branches', 'app'])));
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await settled(t);
    // Asked for again each time: one may have been made since.
    s.branches = const [Branch('later')];
    await press(t, find.bySemanticsLabel('Compare: since the last commit'));
    expect(find.text('Since later'), findsOneWidget);
    expect(find.text('Since topic'), findsNothing);
  });
}
