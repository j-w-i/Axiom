import 'dart:async';

import 'package:axiom/host/proto.dart';
import 'package:axiom/host/session_model.dart';
import 'package:axiom/patterns/completion.dart';
import 'package:axiom/patterns/composer.dart';
import 'package:axiom/shell/drafts.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' show Asked, key, settled, working, x;
import 'shot.dart';

/// Says of each question when it is answered.
class Slow extends Asked {
  final waits = <String, Completer<List<String>>>{};
  final asked = <(String, String?)>[];
  @override
  Future<List<String>> findFiles(String session, String words, {String? agent}) {
    asked.add((words, agent));
    return (waits[words] = Completer()).future;
  }
}

/// An @ in the box: files of the folder, and the other agents.
void main() {
  /// The caret is where the bar is.
  TextEditingValue at(String s) {
    final i = s.indexOf('|');
    return TextEditingValue(
      text: s.replaceFirst('|', ''),
      selection: TextSelection.collapsed(offset: i),
    );
  }

  test('when somebody writes at one', () {
    const table = {
      '@|': (0, 1, ''),
      '@ca|': (0, 3, 'ca'),
      'see @lib/ca|': (4, 11, 'lib/ca'),
      'see @li|b/ca then': (4, 11, 'li'),
      'a\n@ca|': (2, 5, 'ca'),
      '(@ca|': (1, 4, 'ca'),
      // What stands after it is not of it, unless the caret is behind that.
      'see (@ca|)': (5, 8, 'ca'),
      'see @ca|, and': (4, 7, 'ca'),
      'see @ca|re.dart, and': (4, 14, 'ca'),
      'see @ca.|': (4, 8, 'ca.'),
      '@"my no|': (0, 7, 'my no'),
      '@"my no|tes" and': (0, 11, 'my no'),
      'see @"|': (4, 6, ''),
      // Not at the beginning of a word: an address.
      'me@ca|': null,
      'mail me@home.org|': null,
      '@a@b|': null,
      'ca|': null,
      '@ca |': null,
      '@"my notes" |': null,
      '@"my notes"|': null,
      '|@ca': null,
      // In code it is code.
      '`@ov|': null,
      '`a` @ov|': (4, 7, 'ov'),
      '```dart\n@ov|': null,
      '```\nx\n```\n@ov|': (10, 13, 'ov'),
      '~~~\n```\n@ov|': null,
      '````\n```\n@ov|': null,
    };
    for (final MapEntry(key: s, value: want) in table.entries) {
      final t = triggerAt(at(s));
      expect(t == null ? null : (t.start, t.end, t.words), want, reason: s);
    }
    // While an input method composes, its keys are its own.
    const composing = TextEditingValue(
      text: '@ca',
      selection: TextSelection.collapsed(offset: 3),
      composing: TextRange(start: 1, end: 3),
    );
    expect(triggerAt(composing), isNull);
    expect(
      triggerAt(composing.copyWith(selection: const TextSelection(baseOffset: 0, extentOffset: 3))),
      isNull,
    );
    expect(triggerAt(const TextEditingValue(text: '@ca')), isNull, reason: 'no caret');
    expect(triggerAt(at('@${'x' * 301}|')), isNull);
  });

  test('how a file is named, and where it is put', () {
    expect(mentionOf('lib/a.dart'), '@lib/a.dart');
    expect(mentionOf('my notes/a b.md'), '@"my notes/a b.md"');
    // It could not be told from what it is not.
    expect(mentionOf('a "b".md'), isNull);
    expect(mentionOf('a${String.fromCharCode(0x202E)}b'), isNull);
    expect(mentionOf('a\nb'), isNull);
    String put(String s, String w) {
      final from = s.indexOf('<'), to = s.indexOf('>') - 1;
      final v = putWord(TextEditingValue(text: s.replaceAll(RegExp('[<>]'), '')), w, from, to);
      return v.text.replaceRange(v.selection.baseOffset, v.selection.baseOffset, '|');
    }

    expect(put('<>', '@a'), '@a |');
    expect(put('see <@x>', '@a'), 'see @a |');
    expect(put('see <@x> and', '@a'), 'see @a |and');
    expect(put('see<>and', '@a'), 'see @a |and');
    expect(put('see (<@x>).', '@a'), 'see (@a|).');
    final d = Draft();
    expect(d.mention('a b.md'), isTrue);
    d.text.text = '${d.text.text}is wrong';
    d.text.selection = const TextSelection.collapsed(offset: 0);
    expect([d.mention('c.md'), d.mention('d"e f')], [true, false]);
    expect(d.text.text, '@c.md @"a b.md" is wrong');
    d.dispose();
  });

  test('which letters are those that were looked for', () {
    expect(hitsIn('lib/cache.dart', 'cac'), {4, 5, 6});
    expect(hitsIn('cache/cache.dart', 'cache'), {6, 7, 8, 9, 10}, reason: 'the name');
    expect(hitsIn('lib/cache.dart', 'LD'), {0, 10});
    expect(hitsIn('lib/cache.dart', 'xyz'), isNull);
    expect(hitsIn('x', ''), isEmpty);
    // The letters of its folder are not its name's.
    final c = Choice.file('lib/cache.dart', 'lca')!;
    expect(
      [c.label, c.detail, c.insert, c.hits],
      [
        'cache.dart',
        'lib',
        '@lib/cache.dart',
        {0, 1},
      ],
    );
    expect(c.fit('lcq'), isNull);
  });

  final box = find.descendant(of: find.byType(Composer), matching: find.byType(EditableText));
  TextEditingController text(WidgetTester t) => t.widget<EditableText>(box.last).controller;
  Finder row(String label) => find.bySemanticsLabel(RegExp('^${RegExp.escape(label)}'));

  Future<void> shell(
    WidgetTester t,
    Asked s, {
    AxTheme theme = const AxTheme(),
    Size size = const Size(1100, 760),
    double textScale = 1,
  }) async {
    final m = working();
    m.apply([
      Event(m.seq + 1, 0, const AgentAdded('b', 'Careful', x, null, access: Access.ask)),
      Event(m.seq + 2, 0, const AgentAdded('c', 'Reviewer', x, null, access: Access.ask)),
    ]);
    s
      ..current = m
      ..connections = const [key]
      ..now = const Changes(
        repository: true,
        files: [Changed('lib/cache.dart', 'changed'), Changed('old.txt', 'removed')],
      );
    addTearDown(s.dispose);
    final prefs = ValueNotifier(const Prefs());
    addTearDown(prefs.dispose);
    await mount(
      t,
      PrefsScope(prefs, child: Shell(s)),
      size: size,
      dpr: 1,
      theme: theme,
      textScale: textScale,
    );
    await settled(t);
  }

  Future<void> type(WidgetTester t, String s) async {
    await t.enterText(box.last, s);
    await t.pump();
  }

  Future<void> passes(WidgetTester t) async {
    await t.pump(Completion.soon + const Duration(milliseconds: 5));
    await t.pump();
    await t.pump(const Duration(milliseconds: 20));
  }

  testWidgets('agents and files are offered, chosen by keys, and nothing is sent', (t) async {
    for (final (name, theme) in const [
      ('dark', AxTheme()),
      ('light', AxTheme(colors: AxColors.light)),
    ]) {
      final s = Asked()
        ..fits = const ['lib/cache.dart', 'docs/my cache notes.md', 'test/cache_test.dart'];
      await shell(t, s, theme: theme);
      await type(t, 'Look at @ca');
      await passes(t);
      expect(row('Careful, agent, 1 of 4'), findsWidgets);
      expect(row('my cache notes.md, docs, 3 of 4'), findsOneWidget);
      await snap(t, 'mention-$name');
      await t.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await t.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await t.pump();
      await t.sendKeyEvent(LogicalKeyboardKey.enter);
      await t.pump();
      expect(text(t).text, 'Look at @"docs/my cache notes.md" ');
      expect(text(t).selection.baseOffset, text(t).text.length);
      expect(find.bySemanticsLabel('Files and agents'), findsNothing);
      expect(s.calls.where((c) => c.first == 'prompt'), isEmpty);
      // The next Enter is the box's own again.
      await t.sendKeyEvent(LogicalKeyboardKey.enter);
      await settled(t);
      expect(s.calls.where((c) => c.first == 'prompt'), hasLength(1));
      // An agent by its name alone; Tab takes too, and the arrows go round.
      await type(t, 'Ask @re');
      await t.pump();
      await t.sendKeyEvent(LogicalKeyboardKey.tab);
      await t.pump();
      expect(text(t).text, 'Ask Reviewer ');
      await t.pumpWidget(const SizedBox());
    }
  });

  testWidgets('what stands after the word stays, and nothing is offered for what was taken', (
    t,
  ) async {
    final s = Asked()..fits = const ['lib/cache.dart'];
    await shell(t, s);
    for (final (written, taken) in const [
      ('(see @cac|)', '(see @lib/cache.dart|)'),
      ('In @cac|, there', 'In @lib/cache.dart|, there'),
    ]) {
      await type(t, '');
      final at = written.indexOf('|');
      t.testTextInput.updateEditingValue(
        TextEditingValue(
          text: written.replaceFirst('|', ''),
          selection: TextSelection.collapsed(offset: at),
        ),
      );
      await t.pump();
      await passes(t);
      await t.sendKeyEvent(LogicalKeyboardKey.enter);
      await t.pump();
      final v = text(t).value;
      expect(v.text.replaceRange(v.selection.baseOffset, v.selection.baseOffset, '|'), taken);
      await passes(t);
      expect(find.bySemanticsLabel('Files and agents'), findsNothing);
    }
  });

  testWidgets('of one that works in a copy, the files of its copy', (t) async {
    final s = _Where()
      ..current = (SessionModel('s')
        ..apply(const [
          Event(1, 1, SessionCreated('Fix the cache', '/w')),
          Event(2, 2, AgentAdded('a', 'Lead', x, null, access: Access.ask, apart: true)),
        ]))
      ..connections = const [key];
    addTearDown(s.dispose);
    await mount(t, Shell(s), dpr: 1);
    await settled(t);
    await type(t, '@ca');
    await passes(t);
    expect(s.where, ['a']);
  });

  testWidgets('an @ alone offers what has been changed', (t) async {
    final s = Asked()..fits = const ['.gitignore', 'lib/cache.dart'];
    // Wide enough for the panel, which has looked what has been changed.
    await shell(t, s, size: const Size(1440, 900));
    await t.pump(const Duration(seconds: 1));
    await type(t, '@');
    await passes(t);
    expect(row('cache.dart, lib, changed, 3 of 4'), findsOneWidget);
    expect(row('.gitignore, 4 of 4'), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp(r'^old\.txt.* of 4$')), findsNothing);
  });

  testWidgets('Escape closes it for this word, and only that', (t) async {
    final s = Asked()..fits = const ['lib/cache.dart'];
    await shell(t, s);
    await type(t, '@ca');
    await passes(t);
    final menu = find.bySemanticsLabel('Files and agents');
    expect(menu, findsOneWidget);
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await t.pump();
    expect(menu, findsNothing);
    await type(t, '@cac');
    await passes(t);
    expect(menu, findsNothing);
    await type(t, '@cac and @ca');
    await passes(t);
    expect(menu, findsOneWidget);
    // It goes with the keyboard.
    t.widget<EditableText>(box.last).focusNode.unfocus();
    await t.pump();
    await t.pump();
    expect(menu, findsNothing);
  });

  testWidgets('late answers are dropped, and what does not fit is not offered', (t) async {
    final s = Slow();
    await shell(t, s);
    await type(t, '@c');
    await passes(t);
    await type(t, '@ch');
    await passes(t);
    expect([for (final a in s.asked) a.$1], ['c', 'ch']);
    s.waits['ch']!.complete(const ['chart.dart', 'lib/coach.c']);
    await t.pump();
    await t.pump();
    expect(row('chart.dart, 1 of 2'), findsWidgets);
    s.waits['c']!.complete(const ['other.c']);
    await t.pump();
    await t.pump();
    expect(row('other.c'), findsNothing);
    // Until the next answer only what still fits.
    await type(t, '@cha');
    expect(row('chart.dart, 1 of 1'), findsWidgets);
    expect(row('coach.c'), findsNothing);
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await t.pump();
    expect(text(t).text, '@chart.dart ');
    // Not asked for each letter.
    await passes(t);
    expect(s.asked, hasLength(2));
    // One that fails is no trouble.
    await type(t, '@zz');
    await passes(t);
    s.waits['zz']!.completeError(const Failed(1, 'internal', 'no'));
    await t.pump();
    await t.pump();
    expect(find.bySemanticsLabel('Files and agents'), findsNothing);
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await settled(t);
    expect(s.calls.last, ['prompt', 's', 'a', '@zz'], reason: 'nothing is offered: Enter sends');
  });

  testWidgets('one is taken with the pointer, and the keyboard stays', (t) async {
    final s = Asked()..fits = const ['lib/cache.dart', 'b/cache.txt'];
    await shell(t, s);
    await type(t, '@cache');
    await passes(t);
    await t.pump(const Duration(seconds: 1));
    await t.tap(row('cache.txt, b, 2 of 2'));
    await t.pump();
    expect(text(t).text, '@b/cache.txt ');
    expect(t.widget<EditableText>(box.last).focusNode.hasFocus, isTrue);
  });

  testWidgets('many, long and hidden ones, in a small window with large text', (t) async {
    final s = Asked()
      ..fits = [
        'engine/crates/host/src/a/very/long/way/down/to/a/file/that/is/called/cache_of_something.rs',
        'a${String.fromCharCode(0x202E)}cache.rs',
        for (var i = 0; i < 30; i++) 'cache/$i.rs',
      ];
    await shell(t, s, size: const Size(620, 520), textScale: 1.5);
    await type(t, '@cache');
    await passes(t);
    expect(row('0.rs, cache, 2 of 12'), findsWidgets, reason: 'the hidden one is not offered');
    await snap(t, 'mention-long');
    for (var i = 0; i < 11; i++) {
      await t.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    }
    await t.pump();
    await t.pump();
    await snap(t, 'mention-many');
    final r = t.getRect(row('10.rs, cache, 12 of 12').last);
    expect(r.top >= 0 && r.bottom < 520, isTrue, reason: '$r');
    await t.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await t.sendKeyEvent(LogicalKeyboardKey.tab);
    await t.pump();
    expect(text(t).text, startsWith('@engine/crates/host'));
  });
}

/// Remembers in whose files was looked.
class _Where extends Asked {
  final where = <String?>[];
  @override
  Future<List<String>> findFiles(String session, String words, {String? agent}) {
    where.add(agent);
    return super.findFiles(session, words, agent: agent);
  }
}
