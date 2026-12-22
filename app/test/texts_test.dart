import 'dart:async';

import 'package:axiom/host/proto.dart';
import 'package:axiom/shell/settings.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/shell/texts.dart';
import 'package:axiom/ui/controls.dart';
import 'package:axiom/ui/icons.dart';
import 'package:axiom/ui/overlay.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' show Asked, key, settled, working;
import 'shot.dart';

/// The model for short texts, in Settings and in the commit box (decision 0023, W-43).
void main() {
  const haiku = TextsModel('c_1', 'Work', 'anthropic', 'claude-haiku-5-5');
  const all = Changes(
    repository: true,
    branch: 'topic',
    defaultBranch: 'main',
    files: [
      Changed('a.rs', 'changed', digest: 'da'),
      Changed('.env', 'new', digest: 'db'),
    ],
    diff: '--- a.rs\n+++ a.rs\n@@ -1 +1 @@\n-x\n+y\n',
  );
  Finder field(String label) => find.byWidgetPredicate((w) => w is AxField && w.label == label);
  String message(WidgetTester t) => t.widget<AxField>(field('Commit message')).controller!.text;

  Future<void> press(WidgetTester t, Finder f) async {
    await t.ensureVisible(f);
    await t.tap(f);
    await settled(t);
  }

  Future<void> settings(WidgetTester t, Asked s) async {
    addTearDown(s.dispose);
    final prefs = ValueNotifier(const Prefs());
    addTearDown(prefs.dispose);
    await mount(
      t,
      PrefsScope(
        prefs,
        child: Builder(
          builder: (context) => ColoredBox(
            color: Ax.of(context).colors.chassis.fill,
            child: SettingsPage(harnesses: s.harnesses, texts: TextsChoice(s)),
          ),
        ),
      ),
      size: const Size(800, 1000),
    );
    await settled(t);
  }

  Future<void> shell(WidgetTester t, Asked s) async {
    s
      ..current ??= working()
      ..connections = const [key]
      ..now = all;
    unawaited(s.loadTexts());
    addTearDown(s.dispose);
    final prefs = ValueNotifier(const Prefs());
    addTearDown(prefs.dispose);
    await mount(t, PrefsScope(prefs, child: Shell(s)), size: const Size(1600, 900), dpr: 1);
    await settled(t);
  }

  testWidgets('off until chosen, and then it says where what is sent goes', (t) async {
    final s = Asked()..connections = const [key];
    await settings(t, s);
    expect(find.textContaining('Nothing is sent while it is off.'), findsOneWidget);
    await snap(t, 'texts-off');
    await press(t, find.bySemanticsLabel('Writes short texts: Off'));
    final menu = find.byType(AxMenu<(String, String)?>);
    await press(t, find.descendant(of: menu, matching: find.text('Opus 5.5')));
    expect(s.calls.where((c) => c.first == 'texts'), [
      ['texts', key.id, 'claude-opus-5-5'],
    ]);
    expect(find.textContaining('are sent to Anthropic API (Work).'), findsOneWidget);
    await snap(t, 'texts-chosen');
    await press(t, find.bySemanticsLabel('Writes short texts: Opus 5.5'));
    await press(t, find.descendant(of: menu, matching: find.text('Off')));
    expect(s.calls.last, ['texts off']);
    expect(find.textContaining('Nothing is sent while it is off.'), findsOneWidget);
  });

  testWidgets('a program\'s own account and a plan of before are not offered', (t) async {
    final s = Asked()
      ..connections = const [
        Connection('c_p', 'Mine', 'claude-code', signIn: 'claude'),
        Connection('c_o', 'Old', 'chatgpt', problem: 'gone'),
      ];
    await settings(t, s);
    expect(find.textContaining('Needs an account with a key'), findsOneWidget);
    expect(s.calls.where((c) => c.first == 'models'), isEmpty);
  });

  testWidgets('a choice that is refused is said, and nothing is chosen', (t) async {
    final s = Asked()..connections = const [key];
    await settings(t, s);
    s
      ..failsAt = 'texts'
      ..failure = const Failed(1, 'bad_request', 'the provider is not known');
    await press(t, find.bySemanticsLabel('Writes short texts: Off'));
    await press(t, find.text('Opus 5.5'));
    expect(find.textContaining('the provider is not known'), findsOneWidget);
    expect(find.textContaining('Nothing is sent while it is off.'), findsOneWidget);
  });

  testWidgets('no key for it while nothing writes them', (t) async {
    await shell(t, Asked());
    expect(field('Commit message'), findsOneWidget);
    expect(find.bySemanticsLabel('Suggest a message'), findsNothing);
  });

  testWidgets('a suggestion says who wrote it from what; what was written comes back', (t) async {
    final s = Asked()
      ..writes = haiku
      ..suggested = const Suggested(
        'Read the file once\n\nIt was read for every line.',
        haiku,
        whole: false,
        left: [(path: '.env', why: 'kept from agents')],
      );
    await shell(t, s);
    await t.enterText(field('Commit message'), 'wip');
    await settled(t);
    await press(t, find.bySemanticsLabel('Suggest a message'));
    expect(s.calls.where((c) => c.first == 'suggest').single, [
      'suggest',
      ('a.rs', 'da'),
      ('.env', 'db'),
    ]);
    expect(message(t), startsWith('Read the file once'));
    final said = find.textContaining('Written by Haiku 5.5 through Anthropic API (Work).');
    expect(said, findsOneWidget);
    final words = t.widget<Text>(said).data!;
    expect(words, contains('it saw only the first of it'));
    expect(words, contains('Not sent: .env (kept from agents)'));
    expect(s.calls.where((c) => c.first == 'commit'), isEmpty, reason: 'nothing is committed');
    await snap(t, 'texts-suggested');
    await press(t, find.text('Put mine back'));
    expect(message(t), 'wip');
    expect(said, findsNothing);
  });

  testWidgets('its key asks once, and nothing is committed on the way', (t) async {
    final s = Asked()
      ..writes = haiku
      ..suggested = const Suggested('Subject', haiku);
    await shell(t, s);
    await t.enterText(field('Commit message'), 'mine');
    await settled(t);
    s
      ..failsAt = 'suggest'
      ..gate = Completer();
    for (var i = 0; i < 2; i++) {
      await t.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await t.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      await t.sendKeyEvent(LogicalKeyboardKey.keyG);
      await t.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      await t.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await t.pump();
    }
    expect(s.calls.where((c) => c.first == 'suggest'), hasLength(1));
    final commit = find.byWidgetPredicate((w) => w is AxButton && w.label == 'Commit 2 files');
    expect(t.widget<AxButton>(commit).onPressed, isNull);
    s.failure = const Failed(1, 'bad_request', 'the model for short texts failed: busy');
    s.gate!.complete();
    await settled(t);
    expect(find.textContaining('Nothing suggested: '), findsOneWidget);
    expect(message(t), 'mine', reason: 'what was written stays');
    expect(t.widget<AxButton>(commit).onPressed, isNotNull);
    expect(find.byWidgetPredicate((w) => w is AxGlyph && w.icon == AxIcon.edit), findsWidgets);
  });
}
