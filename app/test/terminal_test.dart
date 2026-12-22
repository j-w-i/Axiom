import 'package:axiom/host/proto.dart';
import 'package:axiom/shell/find.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/shell/terminal.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' hide main;
import 'git_test.dart' show press;
import 'shot.dart';

void main() {
  /// What is sent for [key] with these held.
  Future<String?> sent(
    WidgetTester t,
    LogicalKeyboardKey key, {
    bool shift = false,
    bool alt = false,
    bool control = false,
    bool app = false,
    String? character,
  }) async {
    String? out;
    var seen = false;
    bool take(KeyEvent e) {
      if (e.logicalKey != key || e is KeyUpEvent) return false;
      seen = true;
      out = keyBytes(e, appCursor: app);
      return true;
    }

    HardwareKeyboard.instance.addHandler(take);
    final held = [
      if (shift) LogicalKeyboardKey.shiftLeft,
      if (alt) LogicalKeyboardKey.altLeft,
      if (control) LogicalKeyboardKey.controlLeft,
    ];
    for (final k in held) {
      await t.sendKeyDownEvent(k);
    }
    await t.sendKeyEvent(key, character: character);
    for (final k in held.reversed) {
      await t.sendKeyUpEvent(k);
    }
    HardwareKeyboard.instance.removeHandler(take);
    expect(seen, isTrue, reason: '$key');
    return out;
  }

  testWidgets('keys as xterm sends them', (t) async {
    await mount(t, const SizedBox(), dpr: 1);
    const k = LogicalKeyboardKey.f1;
    expect(await sent(t, k), '\x1bOP');
    for (final (key, plain, control) in [
      (LogicalKeyboardKey.f4, '\x1bOS', '\x1b[1;5S'),
      (LogicalKeyboardKey.f5, '\x1b[15~', '\x1b[15;5~'),
      (LogicalKeyboardKey.f12, '\x1b[24~', '\x1b[24;5~'),
      (LogicalKeyboardKey.insert, '\x1b[2~', '\x1b[2;5~'),
      (LogicalKeyboardKey.delete, '\x1b[3~', '\x1b[3;5~'),
      (LogicalKeyboardKey.home, '\x1b[H', '\x1b[1;5H'),
      (LogicalKeyboardKey.end, '\x1b[F', '\x1b[1;5F'),
      (LogicalKeyboardKey.arrowLeft, '\x1b[D', '\x1b[1;5D'),
      (LogicalKeyboardKey.arrowUp, '\x1b[A', '\x1b[1;5A'),
      (LogicalKeyboardKey.keyC, 'c', '\x03'),
      (LogicalKeyboardKey.space, ' ', '\x00'),
      (LogicalKeyboardKey.slash, '/', '\x1f'),
      (LogicalKeyboardKey.bracketLeft, '[', '\x1b'),
    ]) {
      expect(await sent(t, key), plain, reason: '$key');
      expect(await sent(t, key, control: true), control, reason: 'Control $key');
    }
    expect(await sent(t, LogicalKeyboardKey.arrowUp, app: true), '\x1bOA');
    expect(await sent(t, LogicalKeyboardKey.arrowUp, app: true, shift: true), '\x1b[1;2A');
    expect(await sent(t, LogicalKeyboardKey.arrowRight, shift: true, control: true), '\x1b[1;6C');
    expect(await sent(t, LogicalKeyboardKey.arrowDown, alt: true), '\x1b[1;3B');
    expect(await sent(t, LogicalKeyboardKey.arrowLeft, alt: true), '\x1bb', reason: 'a word back');
    expect(await sent(t, LogicalKeyboardKey.tab, shift: true), '\x1b[Z');
    // The window's: they send nothing.
    for (final key in [
      LogicalKeyboardKey.keyC,
      LogicalKeyboardKey.keyV,
      LogicalKeyboardKey.keyD,
      LogicalKeyboardKey.space,
    ]) {
      expect(await sent(t, key, control: true, shift: true), isNull, reason: '$key');
    }
    for (final key in [
      LogicalKeyboardKey.pageUp,
      LogicalKeyboardKey.pageDown,
      LogicalKeyboardKey.home,
      LogicalKeyboardKey.end,
    ]) {
      expect(await sent(t, key, shift: true), isNull, reason: 'Shift $key');
    }
    expect(await sent(t, LogicalKeyboardKey.pageDown, control: true), isNull);
    expect(await sent(t, LogicalKeyboardKey.f6), isNull);
  });

  test('the mouse as xterm says it', () {
    TestWidgetsFlutterBinding.ensureInitialized();
    expect(mouseBytes(0, 4, 2, sgr: true), '\x1b[<0;5;3M');
    expect(mouseBytes(2, 200, 0, sgr: true, down: false), '\x1b[<2;201;1m');
    expect(mouseBytes(0, 0, 0, sgr: true, moves: true), '\x1b[<32;1;1M');
    expect(mouseBytes(64, 0, 0, sgr: true), '\x1b[<64;1;1M');
    expect(mouseBytes(0, 4, 2, sgr: false), '\x1b[M %#');
    expect(mouseBytes(0, 4, 2, sgr: false, down: false), '\x1b[M#%#');
    expect(mouseBytes(0, 200, 2, sgr: false), isNull, reason: 'no byte of text');
  });

  group('in one', () {
    Screen screen(
      int version, {
      bool alternate = false,
      Mouse mouse = Mouse.none,
      bool app = false,
      int back = 0,
      int most = 0,
      String? ended,
    }) => Screen(
      't_1',
      version: version,
      rows: [
        for (var i = 0; i < 20; i++) [Span('line $i of what it said')],
      ],
      cursor: (3, 0),
      alternate: alternate,
      mouse: mouse,
      sgr: true,
      appCursor: app,
      back: back,
      mostBack: most,
      ended: ended,
    );
    Future<Asked> open(WidgetTester t, Screen first) async {
      final s = Asked()
        ..current = working()
        ..connections = const [key]
        ..terms = const [TerminalInfo('t_1', 's', 'zsh'), TerminalInfo('t_2', 's', 'vim')];
      addTearDown(s.dispose);
      final p = ValueNotifier(const Prefs());
      addTearDown(p.dispose);
      await mount(t, PrefsScope(p, child: Shell(s)), size: const Size(1179, 760), dpr: 1);
      await press(t, find.bySemanticsLabel(RegExp('^(Show|Hide) the panel')).first);
      await press(t, find.bySemanticsLabel('New terminal'));
      s.show(first);
      await settled(t);
      s.calls.clear();
      return s;
    }

    List<Object?> typed(Asked s) => [
      for (final c in s.calls)
        if (c.first == 'type') c[1],
    ];
    Offset cell(WidgetTester t, int col, int row) {
      final at = t.getRect(find.textContaining('line $row of', findRichText: true));
      return at.topLeft + Offset(col * 7.2 + 3, at.height / 2);
    }

    Future<void> wheel(WidgetTester t, double dy) async {
      final p = TestPointer(9, PointerDeviceKind.mouse)..hover(cell(t, 2, 2));
      await t.sendEventToBinding(p.scroll(Offset(0, dy)));
      await settled(t);
    }

    testWidgets('a program that wants the mouse has it, unless Shift is held', (t) async {
      final s = await open(t, screen(1, alternate: true, mouse: Mouse.drag));
      final g = await t.startGesture(cell(t, 0, 2), kind: PointerDeviceKind.mouse);
      await g.moveTo(cell(t, 0, 4));
      await g.moveBy(const Offset(1, 1));
      await g.up();
      await settled(t);
      expect(typed(s), ['\x1b[<0;1;3M', '\x1b[<32;1;5M', '\x1b[<0;1;5m'], reason: 'each cell once');
      s.calls.clear();
      await wheel(t, 100);
      await wheel(t, -100);
      expect([for (final x in typed(s)) (x! as String).split(';').first], ['\x1b[<65', '\x1b[<64']);
      // With Shift the mouse chooses text, as ever.
      s.calls.clear();
      await t.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      final h = await t.startGesture(cell(t, 0, 2), kind: PointerDeviceKind.mouse);
      await h.moveTo(cell(t, 6, 2));
      await t.pump();
      await h.up();
      await t.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      await settled(t);
      expect(typed(s), isEmpty);
    });

    testWidgets('the wheel is arrows where a program has the whole screen', (t) async {
      final s = await open(t, screen(1, alternate: true));
      await wheel(t, 53);
      expect(typed(s), ['\x1b[B' * 3]);
      s
        ..calls.clear()
        ..show(screen(2, alternate: true, app: true));
      await settled(t);
      // In little pieces, as two fingers give it: not three lines for each.
      for (var i = 0; i < 5; i++) {
        await wheel(t, -9);
      }
      expect(typed(s), ['\x1bOA' * 3]);
      // And with a shell, through what was said before.
      s
        ..calls.clear()
        ..show(screen(3, most: 100));
      await settled(t);
      await wheel(t, -36);
      expect(s.calls, [
        ['scroll', 2],
      ]);
    });

    testWidgets('its keys page, go to the ends and to another; what ended can be read', (t) async {
      final s = await open(t, screen(1, most: 100, back: 10));
      Future<void> keyed(LogicalKeyboardKey k, {bool control = false}) async {
        final held = control ? LogicalKeyboardKey.controlLeft : LogicalKeyboardKey.shiftLeft;
        await t.sendKeyDownEvent(held);
        await t.sendKeyEvent(k);
        await t.sendKeyUpEvent(held);
        await settled(t);
      }

      await keyed(LogicalKeyboardKey.pageUp);
      await keyed(LogicalKeyboardKey.pageDown);
      await keyed(LogicalKeyboardKey.home);
      await keyed(LogicalKeyboardKey.end);
      expect(s.calls, [
        ['scroll', 29],
        ['scroll', 0],
        ['scroll', 100],
        ['scroll', 0],
      ]);
      // Control with a letter is the program's, and not also the window's.
      s.calls.clear();
      await keyed(LogicalKeyboardKey.keyD, control: true);
      expect(typed(s), ['\x04']);
      expect(find.byType(TerminalView), findsOneWidget, reason: 'the panel is there still');
      s
        ..calls.clear()
        ..show(screen(2, most: 100, ended: 'ended: exit 0'));
      await settled(t);
      await wheel(t, -36);
      expect(s.calls, [
        ['scroll', 2],
      ]);
      await keyed(LogicalKeyboardKey.pageDown, control: true);
      expect(t.widget<TerminalView>(find.byType(TerminalView)).terminal, 't_2');
    });

    testWidgets('Control, Shift and C copies, and interrupts nothing', (t) async {
      final copied = <String>[];
      t.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (c) async {
        if (c.method == 'Clipboard.setData') copied.add((c.arguments as Map)['text'] as String);
        return null;
      });
      addTearDown(
        () => t.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          SystemChannels.platform,
          null,
        ),
      );
      final s = await open(t, screen(1));
      final g = await t.startGesture(cell(t, 0, 2), kind: PointerDeviceKind.mouse);
      await t.pump();
      for (final col in [3, 8, 12]) {
        await g.moveTo(cell(t, col, 2));
        await t.pump(const Duration(milliseconds: 50));
      }
      await g.up();
      await settled(t);
      s.calls.clear();
      await snap(t, 'terminal-copied');
      await t.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await t.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      await t.sendKeyEvent(LogicalKeyboardKey.keyC);
      await t.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      await t.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await settled(t);
      expect(copied.single, startsWith('line 2 of'));
      expect(typed(s), isEmpty);
      expect(find.text('Copied.'), findsOneWidget);
      await snap(t, 'terminal-copied');
    });

    testWidgets('its commands are found by the search, with their keys', (t) async {
      final s = await open(t, screen(1, most: 100));
      await t.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await t.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      await t.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      await t.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await press(t, find.bySemanticsLabel('Search').first);
      await t.enterText(
        find.descendant(of: find.byType(SearchBox), matching: find.byType(EditableText)),
        'terminal',
      );
      await settled(t);
      expect(find.text('Terminal: to the beginning'), findsOneWidget);
      expect(find.text('Shift+Home'), findsOneWidget);
      await snap(t, 'terminal-commands');
      s.calls.clear();
      await press(t, find.text('Terminal: to the beginning'));
      expect(s.calls, contains(equals(['scroll', 100])));
    });
  });
}
