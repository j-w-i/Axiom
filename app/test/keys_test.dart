import 'dart:convert';
import 'dart:io';

import 'package:axiom/host/proto.dart';
import 'package:axiom/patterns/session_panel.dart';
import 'package:axiom/patterns/transcript_parts.dart';
import 'package:axiom/shell/find.dart';
import 'package:axiom/shell/keys_page.dart';
import 'package:axiom/shell/model_picker.dart';
import 'package:axiom/shell/settings.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/shell/terminal.dart';
import 'package:axiom/ui/commands.dart';
import 'package:axiom/ui/keymap.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:axiom/patterns/beside.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' show Asked, key, settled, working;
import 'shot.dart';

/// Keys held down in this order, and the last one pressed.
Future<void> chord(WidgetTester t, List<LogicalKeyboardKey> all) async {
  for (final k in all.take(all.length - 1)) {
    await t.sendKeyDownEvent(k);
  }
  await t.sendKeyEvent(all.last);
  for (final k in all.take(all.length - 1).toList().reversed) {
    await t.sendKeyUpEvent(k);
  }
  await settled(t);
}

const ctrl = LogicalKeyboardKey.controlLeft,
    shift = LogicalKeyboardKey.shiftLeft,
    alt = LogicalKeyboardKey.altLeft,
    cmd = LogicalKeyboardKey.metaLeft;
KeyChord k(String s) => KeyChord.decode(s)!;

void on(bool mac, void Function() f) {
  debugDefaultTargetPlatformOverride = mac ? TargetPlatform.macOS : TargetPlatform.linux;
  try {
    f();
  } finally {
    debugDefaultTargetPlatformOverride = null;
  }
}

/// Answers when it can, as a host does, and not while the page is being built.
class _Later extends Asked {
  @override
  Future<void> loadTexts() async {
    await Future<void>.value();
    return super.loadTexts();
  }
}

void main() {
  group('the table', () {
    test('keys as text are the same keys again', () {
      for (final s in [
        'main+k',
        'main+shift+k',
        'control+alt+f12',
        'f5',
        'main+plus',
        'alt+space',
        'main+num3',
        'main+,',
        'alt+shift+pageup',
        'main+ж',
      ]) {
        expect(k(s).encode(), s);
        expect(KeyChord.decode(k(s).encode()), k(s));
      }
      for (final no in ['', 'main+', 'k+main', 'hyper+k', 'main+main+k', 'main+foo', 'x' * 65]) {
        expect(KeyChord.decode(no), isNull, reason: no);
      }
      // Whatever comes with Axiom can be written down.
      for (final c in Command.values) {
        for (final x in const Keymap().keysOf(c)) {
          expect(KeyChord.decode(x.encode()), x, reason: '$c');
        }
      }
    });

    test('they are written as each system writes them', () {
      final x = k('main+alt+shift+k'), y = k('control+tab');
      on(true, () => expect([x.label, y.label], ['⌥⇧⌘K', '⌃Tab']));
      on(false, () => expect([x.label, y.label], ['Ctrl+Alt+Shift+K', 'Ctrl+Tab']));
      // Elsewhere the main key is Control, and the two are one.
      on(false, () => expect(k('main+k').same(k('control+k')), isTrue));
      on(true, () => expect(k('main+k').same(k('control+k')), isFalse));
    });

    test('what was chosen goes before what came, and has one command only', () {
      on(false, () {
        var m = const Keymap();
        expect(m.isUsual, isTrue);
        expect(m.holder(k('main+k')), Command.find);
        m = m.take(Command.stop, k('main+k'));
        expect(m.holder(k('main+k')), Command.stop);
        expect(m.labelOf(Command.stop), 'Ctrl+K');
        expect(m.holder(k('main+.')), isNull, reason: 'it is in place of the one before');
        expect(m.labelOf(Command.find), isNull);
        expect(m.instead(Command.find), Command.stop);
        expect(m.changed(Command.find), isFalse, reason: 'only what was changed is kept');
        // Asked for again, it goes back, and the other has none.
        final back = m.take(Command.find, k('main+k'));
        expect(back.holder(k('main+k')), Command.find);
        expect(back.keysOf(Command.stop), isEmpty);
        // As it comes: the one it was taken from has its own again.
        expect(m.usual(Command.stop), const Keymap());
        expect(m.usual(Command.stop).labelOf(Command.find), 'Ctrl+K');
      });
    });

    test('there can be two, and none', () {
      on(false, () {
        var m = const Keymap().take(Command.find, k('f3'), another: true);
        expect([for (final x in m.keysOf(Command.find)) x.label], ['Ctrl+K', 'F3']);
        expect(m.take(Command.find, k('f4'), another: true), m, reason: 'two are enough');
        m = m.drop(Command.find, k('main+k'));
        expect([for (final x in m.keysOf(Command.find)) x.label], ['F3']);
        m = m.drop(Command.find, k('f3'));
        expect(m.labelOf(Command.find), isNull);
        expect(m.holder(k('main+k')), isNull);
        expect(Keymap.decode(m.encode()), m, reason: 'that it has none is kept too');
        // What keyboards have at several places stays at all of them beside another, and goes from all.
        final z = const Keymap().take(Command.zoomIn, k('f8'), another: true);
        for (final s in ['main+plus', 'main+shift+=', 'main+=', 'main+numadd', 'f8']) {
          expect(z.holder(k(s)), Command.zoomIn, reason: s);
        }
        expect([for (final x in z.keysOf(Command.zoomIn)) x.label], ['Ctrl++', 'F8']);
        final gone = z.drop(Command.zoomIn, k('main+plus'));
        expect(gone.holder(k('main+=')), isNull);
        expect(gone.labelOf(Command.zoomIn), 'F8');
      });
    });

    test('what another Axiom wrote is left as it was', () {
      const j = {
        'find': ['main+j'],
        'teleport': ['main+shift+t'],
        'stop': ['main+hyper+x'],
        'allow': ['y'],
        'panel': <String>[],
      };
      on(false, () {
        final m = Keymap.decode(jsonDecode(jsonEncode(j)));
        expect(m.labelOf(Command.find), 'Ctrl+J');
        expect(m.labelOf(Command.panel), isNull);
        expect(m.labelOf(Command.stop), 'Ctrl+.', reason: 'what cannot be read is as it comes');
        expect(m.labelOf(Command.allow), 'Ctrl+Shift+Y', reason: 'one key is no yes, however kept');
        expect(m.encode(), j);
        final next = m.take(Command.stop, k('f9'));
        expect(next.encode()['teleport'], ['main+shift+t']);
        expect(next.encode()['stop'], ['f9']);
        expect(next.allUsual().encode(), {
          'teleport': ['main+shift+t'],
        });
        expect(next.allUsual().isUsual, isTrue);
        // By hand a letter may be written large.
        expect(
          Keymap.decode({
            'find': ['main+J'],
          }).holder(k('main+j')),
          Command.find,
        );
        // Two commands with one key: the first has it.
        final both = Keymap.decode({
          'find': ['f3'],
          'stop': ['f3'],
        });
        expect(both.holder(k('f3')), Command.find);
        expect(both.labelOf(Command.stop), 'Ctrl+.');
        for (final no in [
          null,
          3,
          [1],
          {'find': 'main+j'},
          {
            'find': [1],
          },
          {'find': List.filled(9, 'f3')},
        ]) {
          expect(Keymap.decode(no), const Keymap(), reason: '$no');
        }
      });
      const p = Prefs();
      expect(p.encode().containsKey('keys'), isFalse, reason: 'nothing was changed');
      on(false, () {
        final q = p.copyWith(keys: const Keymap().take(Command.find, k('f3')));
        expect(Prefs.decode(jsonDecode(jsonEncode(q.encode()))), q);
        expect(q == p, isFalse);
      });
    });

    test('keys that have another use are refused, and it is said why', () {
      String? no(String s, [Command c = Command.find]) => Keymap.refused(c, k(s));
      for (final mac in [true, false]) {
        on(mac, () {
          for (final s in ['main+up', 'alt+shift+down', 'main+left']) {
            expect(no(s), contains('arrows'), reason: s);
          }
          for (final x in [LogicalKeyboardKey.enter, LogicalKeyboardKey.escape]) {
            expect(Keymap.refused(Command.find, KeyChord(x, main: true)), contains('Enter'));
          }
          expect(no('k'), contains('Hold'));
          expect(no('shift+k'), contains('Hold'));
          expect(no('main+3'), contains('session'));
          expect(no('main+alt+3'), contains('folder'));
          for (final s in ['main+c', 'main+x', 'main+v', 'main+z', 'main+a', 'main+shift+z']) {
            expect(no(s), contains('Writing'), reason: s);
          }
          // Undo comes with one of them, and may have it back.
          expect(no('main+z', Command.undo), isNull);
          for (final s in ['main+j', 'main+alt+k', 'f5', 'shift+f5', 'alt+k', 'control+tab']) {
            expect(no(s), isNull, reason: s);
          }
          // What a yes takes.
          for (final c in [Command.allow, Command.deny]) {
            for (final s in ['main+j', 'alt+k', 'f5']) {
              expect(no(s, c), contains('two'), reason: s);
            }
            for (final s in ['main+shift+j', 'main+alt+k', 'shift+f5']) {
              expect(no(s, c), isNull, reason: s);
            }
          }
        });
      }
      on(true, () {
        for (final s in ['main+q', 'main+w', 'main+h', 'main+m', 'main+alt+h']) {
          expect(no(s), contains('system'), reason: s);
        }
      });
      on(false, () {
        expect(no('alt+f4'), contains('system'));
        expect(no('main+w'), isNull);
        expect(no('control+main+j', Command.allow), contains('two'), reason: 'they are one here');
      });
    });

    test('what is shown is what its person has, and not what came', () {
      // Beside a control, in a menu and in the search: `Keymap.labelOf`.
      final own = RegExp(r'Command\.\w+\.keys\b|\bc\.keys\b');
      for (final f in Directory('lib').listSync(recursive: true).whereType<File>()) {
        final path = f.path.replaceAll(r'\', '/');
        if (!path.endsWith('.dart') || path.endsWith('ui/keymap.dart')) continue;
        expect(own.allMatches(f.readAsStringSync()), isEmpty, reason: path);
      }
    });

    test('every command stands in the list', () {
      expect(Command.values.map(keyGroupOf).toSet(), {
        'Going',
        'Conversation',
        'Agents',
        'Terminal',
        'View',
      });
    });
  });

  Future<(Asked, ValueNotifier<Prefs>)> shell(WidgetTester t, {Prefs was = const Prefs()}) async {
    final s = _Later()
      ..current = working()
      ..connections = const [key];
    addTearDown(s.dispose);
    final prefs = ValueNotifier(was);
    addTearDown(prefs.dispose);
    await mount(t, PrefsScope(prefs, child: Shell(s)), size: const Size(1400, 900), dpr: 1);
    await settled(t);
    return (s, prefs);
  }

  testWidgets('a key is changed by the keyboard alone, and is another one at once', (t) async {
    final (_, prefs) = await shell(t);
    await chord(t, [ctrl, shift, LogicalKeyboardKey.comma]);
    expect(find.byType(SettingsPage), findsOneWidget);
    Future<void> tabTo(String label) async {
      bool there() {
        final at = FocusManager.instance.primaryFocus?.context;
        var found = false;
        at?.visitAncestorElements((e) {
          final w = e.widget;
          if (w is Semantics && (w.properties.label ?? '').startsWith(label)) found = true;
          return !found && w is! Focus;
        });
        // A button's name stands over its focus.
        at?.visitAncestorElements((e) {
          final w = e.widget;
          if (w is Semantics && w.properties.button == true) {
            found = (w.properties.label ?? '').startsWith(label);
            return false;
          }
          return true;
        });
        return found;
      }

      for (var i = 0; i < 90 && !there(); i++) {
        await t.sendKeyEvent(LogicalKeyboardKey.tab);
        await t.pump();
      }
      expect(there(), isTrue, reason: label);
    }

    await tabTo('Keys');
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await settled(t);
    await tabTo('Search: ');
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await settled(t);
    expect(find.byType(KeyRecorder), findsOneWidget);
    // Refused: it says why, and goes on listening.
    await chord(t, [ctrl, LogicalKeyboardKey.keyC]);
    expect(find.textContaining('Ctrl+C: Writing has it'), findsOneWidget);
    // Of another: the window does not do it meanwhile, and nothing is moved without a word.
    await chord(t, [ctrl, LogicalKeyboardKey.keyB]);
    expect(
      find.text('Ctrl+B is used by Show or hide the sidebar. Use it here instead?'),
      findsOneWidget,
    );
    expect(find.text('Search'), findsWidgets, reason: 'the sidebar is still there');
    expect(prefs.value.keys.isUsual, isTrue);
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await settled(t);
    expect(prefs.value.keys.encode(), {
      'find': ['main+b'],
    });
    expect(find.byType(KeyRecorder), findsNothing);
    expect(find.text('Comes with Ctrl+K'), findsOneWidget);
    expect(find.text('Ctrl+B is used by Search'), findsOneWidget);
    // Beside what it does, and when it is pressed.
    expect(find.text('Ctrl+B'), findsOneWidget);
    expect(t.widget<NavRow>(find.widgetWithText(NavRow, 'Search')).keys, 'Ctrl+B');
    await chord(t, [ctrl, LogicalKeyboardKey.keyK]);
    expect(find.byType(SearchBox), findsNothing);
    await chord(t, [ctrl, LogicalKeyboardKey.keyB]);
    expect(find.byType(SearchBox), findsOneWidget);
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await settled(t);
    // Escape leaves the keys as they are, and the page where it is.
    await t.ensureVisible(find.byKey(const ValueKey(Command.stop)));
    await t.tap(find.byKey(const ValueKey(Command.stop)));
    await settled(t);
    expect(find.byType(KeyRecorder), findsOneWidget);
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await settled(t);
    expect(find.byType(KeyRecorder), findsNothing);
    expect(find.byType(SettingsPage), findsOneWidget);
    await t.ensureVisible(find.text('Reset all keys'));
    await t.tap(find.text('Reset all keys'));
    await settled(t);
    expect(prefs.value, const Prefs());
    expect(find.bySemanticsLabel('All keys are as they come'), findsOneWidget);
    expect(find.text('Reset all keys'), findsNothing);
  });

  testWidgets('the list, looked through by name and by pressing', (t) async {
    final prefs = ValueNotifier(
      Prefs(keys: const Keymap().take(Command.findHere, k('f3'), another: true)),
    );
    addTearDown(prefs.dispose);
    await mount(
      t,
      PrefsScope(
        prefs,
        child: const AxCanvas(
          child: SingleChildScrollView(padding: EdgeInsets.all(24), child: KeysPart(open: true)),
        ),
      ),
      size: const Size(700, 1240),
    );
    await snap(t, 'keys');
    expect(find.text('F3'), findsOneWidget);
    await t.enterText(find.byType(EditableText), 'sess');
    await settled(t);
    expect(find.text('New session'), findsOneWidget);
    expect(find.text('Zoom in'), findsNothing);
    expect(find.text('View'), findsNothing, reason: 'no heading over nothing');
    await t.enterText(find.byType(EditableText), 'nonesuch');
    await settled(t);
    expect(find.text('No results'), findsOneWidget);
    Future<void> by(List<LogicalKeyboardKey> all) async {
      if (find.text('Show all').evaluate().isNotEmpty) {
        await t.tap(find.text('Show all'));
        await settled(t);
      }
      await t.tap(find.text('Find by keys'));
      await settled(t);
      await chord(t, all);
    }

    await by([LogicalKeyboardKey.f3]);
    expect(find.text('Find in the conversation'), findsOneWidget);
    expect(find.text('New session'), findsNothing);
    await by([ctrl, LogicalKeyboardKey.keyJ]);
    expect(find.text('Ctrl+J: Nothing uses it.'), findsOneWidget);
    await by([ctrl, LogicalKeyboardKey.digit4]);
    expect(find.textContaining('It goes to a session'), findsOneWidget);
    await t.tap(find.text('Show all'));
    await settled(t);
    // What stands under a row that is changed.
    await t.tap(find.byKey(const ValueKey(Command.findHere)));
    await settled(t);
    await snap(t, 'keys-change');
    expect(find.text('Add another'), findsNothing, reason: 'it has two');
    await t.tap(find.text('Remove Ctrl+F'));
    await settled(t);
    expect(prefs.value.keys.encode(), {
      'findHere': ['f3'],
    });
    await t.tap(find.byKey(const ValueKey(Command.stop)));
    await settled(t);
    await t.tap(find.text('Add another'));
    await settled(t);
    await chord(t, [LogicalKeyboardKey.f3]);
    await snap(t, 'keys-clash');
    await t.tap(find.text('Use it here'));
    await settled(t);
    expect(prefs.value.keys.encode(), {
      'findHere': <String>[],
      'stop': ['main+.', 'f3'],
    });
    expect(find.text('None'), findsWidgets);
  });

  testWidgets('there is room for it in a small window with large text', (t) async {
    final prefs = ValueNotifier(
      Prefs(
        keys: const Keymap()
            .take(Command.findHere, k('main+alt+shift+f12'))
            .take(Command.findHere, k('main+alt+shift+f11'), another: true),
      ),
    );
    addTearDown(prefs.dispose);
    await mount(
      t,
      PrefsScope(
        prefs,
        child: const AxCanvas(child: SingleChildScrollView(child: KeysPart(open: true))),
      ),
      size: const Size(420, 800),
      textScale: 2,
      theme: const AxTheme(colors: AxColors.light),
    );
    await t.ensureVisible(find.byKey(const ValueKey(Command.findHere)));
    await t.tap(find.byKey(const ValueKey(Command.findHere)));
    await settled(t);
    await t.ensureVisible(find.text('Reset'));
    await t.pump();
    await snap(t, 'keys-small');
  });

  for (final mac in [true, false]) {
    testWidgets('what types a character is told from what is a key', (t) async {
      Future<KeyChord?> press(
        List<LogicalKeyboardKey> held,
        LogicalKeyboardKey k, [
        PhysicalKeyboardKey at = PhysicalKeyboardKey.keyK,
      ]) async {
        for (final h in held) {
          await t.sendKeyDownEvent(h);
        }
        final got = KeyChord.of(
          KeyDownEvent(physicalKey: at, logicalKey: k, timeStamp: Duration.zero),
        );
        for (final h in held) {
          await t.sendKeyUpEvent(h);
        }
        return got;
      }

      const typed = LogicalKeyboardKey(0x2DA);
      // With Option a letter is another character: it is known by where it is, on macOS.
      expect(await press([alt], typed), mac ? k('alt+k') : const KeyChord(typed, alt: true));
      if (!mac) {
        // AltGr, which the test's keyboard does not have.
        const at = PhysicalKeyboardKey.altRight, graph = LogicalKeyboardKey.altGraph;
        final keys = HardwareKeyboard.instance;
        keys.handleKeyEvent(
          const KeyDownEvent(physicalKey: at, logicalKey: graph, timeStamp: Duration.zero),
        );
        expect(await press([ctrl], LogicalKeyboardKey.keyQ), isNull);
        keys.handleKeyEvent(
          const KeyUpEvent(physicalKey: at, logicalKey: graph, timeStamp: Duration.zero),
        );
      }
      // The system's own key elsewhere.
      expect(await press([cmd], LogicalKeyboardKey.keyK), mac ? k('main+k') : isNull);
    }, variant: TargetPlatformVariant.only(mac ? TargetPlatform.macOS : TargetPlatform.linux));
  }

  testWidgets('a key the window took is nobody else\'s while it is held down', (t) async {
    await shell(t);
    final heard = <LogicalKeyboardKey>[], root = FocusManager.instance.rootScope;
    root.onKeyEvent = (_, e) {
      heard.add(e.logicalKey);
      return KeyEventResult.ignored;
    };
    addTearDown(() => root.onKeyEvent = null);
    final b = LogicalKeyboardKey.keyB;
    await t.sendKeyDownEvent(ctrl);
    expect(await t.sendKeyDownEvent(b), isTrue);
    await settled(t);
    final shown = find.text('Accounts').evaluate().length;
    expect(await t.sendKeyRepeatEvent(b), isTrue);
    await settled(t);
    expect(find.text('Accounts').evaluate().length, shown, reason: 'it is done once');
    expect(heard, isNot(contains(b)));
    await t.sendKeyUpEvent(b);
    // Another one that it did not take goes where it went.
    expect(await t.sendKeyDownEvent(LogicalKeyboardKey.keyJ), isFalse);
    expect(await t.sendKeyRepeatEvent(LogicalKeyboardKey.keyJ), isFalse);
    expect(heard, contains(LogicalKeyboardKey.keyJ));
    await t.sendKeyUpEvent(LogicalKeyboardKey.keyJ);
    await t.sendKeyUpEvent(ctrl);
  });

  testWidgets('a number is a model while they are chosen from, and a session after', (t) async {
    final (s, _) = await shell(t);
    s.sessions = [
      for (final id in ['s1', 's2'])
        SessionInfo.decode({
          'id': id,
          'title': id,
          'created': 0,
          'updated': 0,
          'last_seq': 0,
          'running': false,
        }),
    ];
    bool opened() => s.calls.any((c) => c.first == 'open');
    await chord(t, [ctrl, shift, LogicalKeyboardKey.keyM]);
    expect(find.byType(ModelPicker), findsOneWidget);
    await chord(t, [ctrl, LogicalKeyboardKey.digit2]);
    expect(opened(), isFalse);
    if (find.byType(ModelPicker).evaluate().isNotEmpty) {
      await t.sendKeyEvent(LogicalKeyboardKey.escape);
      await settled(t);
    }
    await chord(t, [ctrl, LogicalKeyboardKey.digit2]);
    expect(opened(), isTrue);
  });

  testWidgets('no key goes round what a yes waits for', (t) async {
    final prefs = Prefs(keys: const Keymap().take(Command.allow, k('main+alt+k')));
    final (s, _) = await shell(t, was: prefs);
    final bar = find.byType(RequestBar);
    s.current!.apply([
      Event(
        900,
        900,
        RequestOpened(
          'q',
          'a',
          'wants to run',
          [for (var i = 0; i < 90; i++) 'line $i'].join('\n'),
          'Once',
          Answerable.live,
        ),
      ),
    ]);
    await t.pump();
    expect(bar, findsOneWidget);
    Future<void> yes() => chord(t, [ctrl, alt, LogicalKeyboardKey.keyK]);
    bool answered() => s.calls.any((c) => c.first == 'answer');
    await t.sendKeyDownEvent(ctrl);
    await t.sendKeyDownEvent(alt);
    await t.sendKeyEvent(LogicalKeyboardKey.keyK);
    await t.sendKeyUpEvent(alt);
    await t.sendKeyUpEvent(ctrl);
    expect(answered(), isFalse, reason: 'it has just come');
    await t.pump(AxMotion.settle);
    await yes();
    expect(answered(), isFalse, reason: 'its end has not been seen');
    await t.drag(
      find.descendant(of: bar, matching: find.byType(Scrollable)),
      const Offset(0, -9000),
    );
    await t.pumpAndSettle(const Duration(milliseconds: 50));
    await chord(t, [ctrl, shift, LogicalKeyboardKey.keyY]);
    expect(answered(), isFalse, reason: 'that key is no yes any more');
    await yes();
    expect(answered(), isTrue);
  });

  for (final mac in [true, false]) {
    testWidgets('a terminal keeps what is its own, and the window the rest', (t) async {
      final was = Prefs(
        keys: const Keymap().take(Command.list, k('alt+k')).take(Command.access, k('main+shift+u')),
      );
      final (s, prefs) = await shell(t, was: was);
      await t.tap(find.bySemanticsLabel(RegExp('^(Show|Hide) the panel')).first);
      await settled(t);
      if (!Terminals.made) return;
      await t.ensureVisible(find.bySemanticsLabel('New terminal'));
      await t.tap(find.bySemanticsLabel('New terminal'));
      await settled(t);
      s.show(
        const Screen(
          't_1',
          version: 1,
          rows: [
            [Span(r'w$ ls')],
          ],
          cursor: (0, 4),
        ),
      );
      await settled(t);
      List<Object?> typed() => [
        for (final c in s.calls)
          if (c.first == 'type') c[1],
      ];
      // Control with a letter is the shell's: it ends what runs, and opens no search here.
      await chord(t, [ctrl, LogicalKeyboardKey.keyK]);
      await chord(t, [ctrl, LogicalKeyboardKey.keyD]);
      await chord(t, [alt, LogicalKeyboardKey.keyK]);
      expect(typed(), ['\x0b', '\x04', '\x1bk']);
      expect(find.byType(SearchBox), findsNothing);
      expect(find.byType(TerminalView), findsOneWidget);
      // What the window takes is not typed as well.
      final zoom = prefs.value.zoom;
      await chord(t, [mac ? cmd : ctrl, LogicalKeyboardKey.minus]);
      expect(prefs.value.zoom, lessThan(zoom));
      await chord(t, [mac ? cmd : ctrl, shift, LogicalKeyboardKey.keyF]);
      expect(typed(), hasLength(3));
      expect(find.byType(TerminalView), findsNothing, reason: 'the files are searched');
    }, variant: TargetPlatformVariant.only(mac ? TargetPlatform.macOS : TargetPlatform.linux));
  }
}
