import 'dart:io';
import 'dart:ui' as ui;

import 'package:axiom/host/proto.dart';
import 'package:axiom/patterns/attached.dart';
import 'package:axiom/shell/attach.dart';
import 'package:axiom/shell/new_session.dart';
import 'package:axiom/shell/outside.dart';
import 'package:axiom/shell/schedules.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/ui/controls.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' as a show Asked, key, settled, working;
import 'drop_test.dart' show FakeDrags;
import 'shot.dart';

/// A host that keeps what is sent up to it.
class Keeps extends a.Asked {
  final kept = <String, Uint8List>{};
  final gone = <String>[];

  /// Why the next does not go.
  String? refuses;
  @override
  Future<Attached?> attach(
    String name,
    int bytes,
    Future<Uint8List> Function(int most) read, {
    required bool Function() wanted,
  }) async {
    final b = await read(bytes);
    if (refuses case final why?) {
      refuses = null;
      throw Failed(1, 'bad_request', why);
    }
    if (!wanted()) return null;
    final id = 'at_${kept.length}';
    kept[id] = b;
    return name.endsWith('.png')
        ? Attached(id, name, AttachedKind.image, bytes, width: 640, height: 400)
        : Attached(id, name, AttachedKind.text, bytes);
  }

  @override
  Future<Uint8List> attached(String id) async => kept[id]!;
  @override
  Future<void> unattach(String id) async => gone.add(id);
  @override
  Future<void> promptWith(
    String session,
    String agent,
    String text,
    List<String> attached, {
    String? key,
    bool after = false,
  }) async {
    calls.add(['with', session, agent, text, attached]);
    if (failure case final f?) throw f;
  }

  @override
  Future<String> takeBack(String session, String agent, String item) async =>
      'And this\n\n(From Axiom: attached by the person, as files you can read:\n/s/1 (8 B))';
}

/// A picture as a screen would be.
Future<Uint8List> picture() async {
  final r = ui.PictureRecorder(), c = Canvas(r);
  void box(double x, double y, double w, double h, int v) =>
      c.drawRect(Rect.fromLTWH(x, y, w, h), Paint()..color = Color(v));
  box(0, 0, 640, 400, 0xFFE8ECF2);
  box(0, 0, 160, 400, 0xFF38445C);
  for (var i = 0; i < 6; i++) {
    box(190, 40.0 + i * 56, 380 - i * 40, 26, i == 2 ? 0xFFD0453F : 0xFFB4BECE);
  }
  final image = await r.endRecording().toImage(640, 400);
  return (await image.toByteData(format: ui.ImageByteFormat.png))!.buffer.asUint8List();
}

void main() {
  late Directory dir;
  setUp(() => dir = Directory.systemTemp.createTempSync('axiom-attach'));
  tearDown(() => dir.deleteSync(recursive: true));

  String file(String name, List<int> b) => (File('${dir.path}/$name')..writeAsBytesSync(b)).path;

  /// The disk is read, and pictures are decoded, outside of a test's time.
  Future<void> really(WidgetTester t, [void Function()? f]) async {
    await t.runAsync(() async {
      f?.call();
      await Future<void>.delayed(const Duration(milliseconds: 120));
    });
    await a.settled(t);
    await t.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 60)));
    await a.settled(t);
  }

  Future<(Keeps, FakeDrags)> shell(
    WidgetTester t, {
    Size size = const Size(1100, 760),
    AxTheme theme = const AxTheme(),
    double textScale = 1,
  }) async {
    final s = Keeps()
      ..current = a.working()
      ..connections = const [a.key];
    addTearDown(s.dispose);
    final drags = FakeDrags();
    await mount(
      t,
      Shell(s, drags: drags),
      size: size,
      theme: theme,
      textScale: textScale,
    );
    await a.settled(t);
    return (s, drags);
  }

  final box = find.byType(EditableText);
  Future<void> press(WidgetTester t, String label) async {
    await t.tap(find.bySemanticsLabel(label).first);
    // What was begun outside of the test's time is heard of there.
    await really(t);
  }

  testWidgets('files are chosen, shown over the words, and go with them', (t) async {
    final semantics = t.ensureSemantics();
    final (s, _) = await shell(t);
    final shot = await t.runAsync(picture);
    final was = several;
    addTearDown(() => several = was);
    several = () async => [file('shot.png', shot!), file('log.txt', 'one\n'.codeUnits)];
    await really(t, () => t.widget<AxButton>(find.keyOf('Attach')).onPressed!());
    expect(find.text('shot.png'), findsOneWidget);
    expect(find.text('640 × 400'), findsOneWidget);
    expect(find.text('log.txt'), findsOneWidget);
    await t.enterText(box.last, 'What is wrong here?');
    await a.settled(t);
    await snap(t, 'attach-composer');
    // Each goes by its key, with the mouse or without.
    expect(find.bySemanticsLabel('Remove log.txt'), findsOneWidget);
    await press(t, 'Remove log.txt');
    expect(find.text('log.txt'), findsNothing);
    expect(s.gone, ['at_1']);
    await press(t, 'Send');
    expect(s.calls.last, [
      'with',
      's',
      'a',
      'What is wrong here?',
      ['at_0'],
    ]);
    expect(find.text('shot.png'), findsNothing);
    expect(t.widget<EditableText>(box.last).controller.text, isEmpty);
    semantics.dispose();
  });

  testWidgets('what is refused says why, holds the message, and can be tried again', (t) async {
    final (s, drags) = await shell(t);
    s.refuses = 'x.txt: there is no more room for what is attached to messages';
    await really(
      t,
      () => drags.dropped!([
        file('x.txt', [65]),
      ]),
    );
    await t.enterText(box.last, 'Read it');
    await a.settled(t);
    expect(find.textContaining('no more room'), findsOneWidget);
    await snap(t, 'attach-refused');
    await press(t, 'Send');
    expect(s.calls.where((c) => c.first == 'with'), isEmpty);
    expect(find.textContaining('x.txt is not attached.'), findsOneWidget);
    expect(t.widget<EditableText>(box.last).controller.text, 'Read it');
    await really(t, () => t.widget<AxButton>(find.widgetWithText(AxButton, 'Again')).onPressed!());
    expect(find.textContaining('no more room'), findsNothing);
    // Nobody answered: what was to go is still there, and is said once.
    s.failure = const Failed(1, 'internal', 'the host is gone');
    await press(t, 'Send');
    expect(find.text('x.txt'), findsOneWidget);
    s.failure = null;
    await press(t, 'Send');
    expect(s.calls.last.last, ['at_0']);
    expect(find.text('x.txt'), findsNothing);
  });

  testWidgets('Backspace on what is attached takes it away', (t) async {
    final (s, drags) = await shell(t);
    await really(
      t,
      () => drags.dropped!([
        file('x.txt', [65]),
      ]),
    );
    final remove = find.keyOf('Remove x.txt');
    // To it by the keyboard alone, from where one writes.
    await t.tap(box.last);
    for (var n = 0; n < 40; n++) {
      if (Focus.of(t.element(find.descendant(of: remove, matching: find.byType(CustomPaint)).last))
          .hasFocus) {
        break;
      }
      expect(n, lessThan(39), reason: 'it is not reached');
      await t.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      await t.sendKeyEvent(LogicalKeyboardKey.tab);
      await t.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      await t.pump();
    }
    await t.sendKeyEvent(LogicalKeyboardKey.backspace);
    await a.settled(t);
    expect(find.text('x.txt'), findsNothing);
    expect(s.gone, ['at_0']);
    expect(t.widget<EditableText>(box.last).focusNode.hasFocus, isTrue);
  });

  testWidgets('a long paste is a file, and a short one is words', (t) async {
    final (s, _) = await shell(t);
    var clip = 'short';
    t.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (c) async {
      return c.method == 'Clipboard.getData' ? {'text': clip} : null;
    });
    addTearDown(
      () =>
          t.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null),
    );
    Future<void> paste() async {
      await t.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await t.sendKeyEvent(LogicalKeyboardKey.keyV);
      await t.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await really(t);
    }

    await t.tap(box.last);
    await a.settled(t);
    String words() => t.widget<EditableText>(box.last).controller.text;
    await paste();
    expect(words(), 'short');
    clip = List.filled(3000, 'a line of a log').join('\n');
    await paste();
    expect(words(), 'short');
    expect(find.text('3000 lines'), findsOneWidget);
    await snap(t, 'attach-pasted');
    await press(t, 'Put in the message');
    expect(words(), 'short\n\n$clip');
    expect(find.text('3000 lines'), findsNothing);
    expect(s.gone, ['at_0']);
  });

  testWidgets('what went with a message is seen in the conversation, and comes back with it', (
    t,
  ) async {
    for (final (name, theme, size, scale) in [
      ('attach-said', const AxTheme(), const Size(1100, 760), 1.0),
      ('attach-said-light', const AxTheme(colors: AxColors.light), const Size(1100, 760), 1.0),
      ('attach-said-narrow', const AxTheme(), const Size(520, 700), 1.5),
    ]) {
      final (s, _) = await shell(t, theme: theme, size: size, textScale: scale);
      s.kept['p'] = (await t.runAsync(picture))!;
      const note = '(From Axiom: attached by the person, as files you can read:\n/s/1-a (8 B))';
      const pic = Attached('p', 'shot.png', AttachedKind.image, 9000, width: 640, height: 400);
      const log = Attached('l', 'server.log', AttachedKind.text, 48000);
      s.current!.apply(const [
        Event(101, 1, ItemStarted('x', 'r', 'a', ItemKind.prompt, '', null, attached: [pic, log])),
        Event(102, 1, ItemDelta('x', 'What is wrong here?\n\n$note')),
        Event(103, 1, ItemEnded('x', Outcome.completed, 'What is wrong here?\n\n$note', null)),
        Event(104, 1, ItemStarted('y', 'r', 'a', ItemKind.prompt, '', null, attached: [log])),
        Event(105, 1, ItemEnded('y', Outcome.completed, note, null)),
        Event(106, 1, ItemStarted('z', 'r', 'a', ItemKind.prompt, '', null, attached: [log])),
        Event(107, 1, ItemEnded('z', Outcome.completed, 'And this\n\n$note', null)),
        Event(108, 1, PromptWaits('a', 'z')),
      ]);
      await really(t);
      expect(find.text('What is wrong here?', findRichText: true), findsOneWidget);
      expect(find.textContaining('From Axiom', findRichText: true), findsNothing);
      expect(find.text('Attached', findRichText: true), findsNothing);
      expect(find.byType(AttachedPicture), findsOneWidget);
      await snap(t, name);
      if (name != 'attach-said') continue;
      expect(s.current!.agents['a']!.said.take(2), ['And this', 'What is wrong here?']);
      await press(t, 'Edit');
      expect(t.widget<EditableText>(box.last).controller.text, 'And this');
      expect(
        find.descendant(of: find.byType(EnclosedRow), matching: find.text('server.log')),
        findsOneWidget,
      );
      await press(t, 'Send');
      expect(s.calls.last, [
        'with',
        's',
        'a',
        'And this',
        ['l'],
      ]);
    }
  });

  testWidgets('files go with the first words of a session too', (t) async {
    final (s, drags) = await shell(t);
    await t.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await t.sendKeyEvent(LogicalKeyboardKey.keyN);
    await t.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await a.settled(t);
    await really(
      t,
      () => drags.dropped!([
        file('plan.txt', [65, 66]),
      ]),
    );
    expect(find.text('plan.txt'), findsOneWidget);
    await snap(t, 'attach-start');
    // It is a page for a session, and what is dropped on it stays with it.
    expect(s.calls.where((c) => c.first == 'with'), isEmpty);
    // Files are enough to begin with, and name it.
    await press(t, 'Start session');
    expect(s.calls.firstWhere((c) => c.first == 'create')[1], 'plan.txt');
    final said = s.calls.singleWhere((c) => c.first == 'with');
    expect(
      [said[1], said[3], said[4]],
      [
        's_new',
        '',
        ['at_0'],
      ],
    );
  });

  testWidgets('what a schedule will say takes no files', (t) async {
    final (s, _) = await shell(t);
    final d = ScheduleDraft(s);
    addTearDown(d.dispose);
    await t.pumpWidget(const SizedBox());
    await mount(t, StartPage(d, onStarted: (_) {}, onAccounts: () {}));
    expect(find.byType(EditableText), findsWidgets);
    expect(find.keyOf('Attach'), findsNothing);
  });

  test('what is in a folder for keys is not read, and neither is a folder', () async {
    final s = Keeps(), all = Enclosures();
    final ssh = Directory('${dir.path}/.ssh')..createSync();
    all.files(s, [(File('${ssh.path}/config')..writeAsStringSync('x')).path, ssh.path]);
    while (all.all.any((e) => e.going)) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
    expect(all.all.first.problem, contains('folder for keys'));
    expect(s.kept, isEmpty);
    await expectLater(all.names(all.all), throwsA(isA<Failed>()));
    // One more than may go says so, and the rest is not taken.
    all.files(s, [
      for (var i = 0; i < 40; i++) file('f$i', [65]),
    ]);
    expect(all.all.length, Attached.most + 1);
    expect(all.all.last.problem, contains('At most 20'));
    // Nobody waits for what was removed while it went up.
    final last = Enclosures()
      ..files(s, [
        file('late', [65]),
      ]);
    last
      ..remove(s, last.all.single)
      ..dispose();
    await Future<void>.delayed(const Duration(milliseconds: 100));
    all.dispose();
    s.dispose();
  });

  test('only files are files', () async {
    expect(await filesOf([file('a', []), file('b', [])]), hasLength(2));
    expect(await filesOf([file('a', []), dir.path]), isEmpty);
    expect(await filesOf(['a']), isEmpty);
  });
}

extension on CommonFinders {
  /// A key that shows only an icon, by its name.
  Finder keyOf(String label) => find.byWidgetPredicate(
    (w) => w is AxButton && w.label == label,
    description: 'the key $label',
  );
}
