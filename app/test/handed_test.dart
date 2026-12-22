import 'package:axiom/host/filled.dart';
import 'package:axiom/patterns/composer.dart';
import 'package:axiom/shell/handed.dart';
import 'package:axiom/shell/new_session.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' show Asked, key, settled, working;
import 'keys_test.dart' show chord, ctrl;
import 'shot.dart';

/// Words that a terminal hands to the window (`axiom open --prompt`).
void main() {
  Future<Asked> shell(WidgetTester t) async {
    final s = Asked()
      ..current = working()
      ..connections = const [key];
    addTearDown(s.dispose);
    await mount(t, Shell(s), size: const Size(1100, 760));
    await settled(t);
    return s;
  }

  final box = find.descendant(of: find.byType(Composer), matching: find.byType(EditableText));
  String written(WidgetTester t) => t.widget<EditableText>(box).controller.text;
  Future<void> press(WidgetTester t, String label) async {
    await t.tap(find.text(label));
    await settled(t);
  }

  /// What would begin something, of all that was asked of the host.
  Iterable<Object?> begun(Asked s) =>
      s.calls.map((c) => c.first).where(const {'create', 'add', 'prompt'}.contains);

  testWidgets('they stand in the box of a new session, it is said where they are from, and nothing '
      'is sent', (t) async {
    final s = await shell(t);
    s.onFilled!('/me/web', const Filled('Fix the cache.\n\nThen test it.', hidden: 3));
    await t.pump();
    await t.pump();
    expect(find.byType(StartPage), findsOneWidget);
    expect(written(t), 'Fix the cache.\n\nThen test it.');
    expect(find.text('Filled in from outside. Read it before you send it.'), findsOneWidget);
    expect(find.text('3 characters that cannot be seen were taken out.'), findsOneWidget);
    expect(find.textContaining('web'), findsWidgets);
    // A key that was meant for something else sends nothing.
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await t.pump();
    expect(begun(s), isEmpty);
    await t.pump(AxMotion.settle);
    await snap(t, 'handed');
    expect(begun(s), isEmpty);
    // Changed, they are from outside all the same; taken out, they are not there.
    await t.enterText(box, 'Fix the cache, please.');
    await settled(t);
    expect(find.textContaining('Filled in from outside'), findsOneWidget);
    await press(t, 'Clear');
    expect(written(t), isEmpty);
    expect(find.byType(HandedNote), findsNothing);
  });

  testWidgets('what its person was writing stays until they say so, and comes back', (t) async {
    final s = await shell(t);
    await chord(t, [ctrl, LogicalKeyboardKey.keyN]);
    await t.enterText(box, 'My own words');
    await settled(t);
    s.onFilled!('/me/web', const Filled('From outside'));
    await settled(t);
    expect(written(t), 'My own words');
    expect(find.text('More was handed in from outside, for web.'), findsOneWidget);
    expect(find.text('From outside'), findsOneWidget);
    await snap(t, 'handed-more');
    await press(t, 'Ignore');
    expect((written(t), find.byType(HandedNote).evaluate().length), ('My own words', 0));

    s.onFilled!('/me/web', const Filled('From outside'));
    await settled(t);
    await press(t, 'Put mine aside');
    expect(written(t), 'From outside');
    expect(find.textContaining('Filled in from outside'), findsOneWidget);
    await press(t, 'Back to mine');
    expect((written(t), find.byType(HandedNote).evaluate().length), ('My own words', 0));

    s.onFilled!('/me/web', const Filled('From outside'));
    await settled(t);
    await press(t, 'Add to mine');
    expect(written(t), 'My own words\n\nFrom outside');
    expect(find.textContaining('Filled in from outside'), findsOneWidget);
    expect(begun(s), isEmpty);
  });

  testWidgets('there is room for it in a small window with large text', (t) async {
    final say = TextEditingController(text: 'mine'), folder = TextEditingController();
    final h = Handed(say, folder)..take('/me/${'long' * 30}', Filled('From outside ' * 40));
    addTearDown(() {
      h.dispose();
      say.dispose();
      folder.dispose();
    });
    await mount(
      t,
      Center(
        child: ListenableBuilder(listenable: h, builder: (_, _) => HandedNote(h)),
      ),
      size: const Size(420, 700),
      textScale: 2,
      dpr: 1,
    );
    expect(t.takeException(), isNull);
    h.replace();
    await settled(t);
    expect(find.text('Back to mine'), findsOneWidget);
  });

  testWidgets('while nobody looks at the window they cannot be sent', (t) async {
    final s = await shell(t);
    addTearDown(() => t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed));
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    s.onFilled!('/me/web', const Filled('From outside'));
    await settled(t);
    await settled(t);
    bool ready() => t.widget<Composer>(find.byType(Composer)).ready!;
    // It would be ready with words of its person's.
    expect(ready(), isFalse);
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await t.pump();
    expect(ready(), isFalse);
    await t.pump(AxMotion.settle);
    await t.pump();
    expect(ready(), isTrue);
  });

  test('what was put aside is its person\'s, and not what came before', () {
    final say = TextEditingController(text: 'mine'), folder = TextEditingController(text: '/a');
    final h = Handed(say, folder)
      ..take('/b', const Filled('one', hidden: 1))
      ..replace();
    expect((say.text, folder.text, h.aside, h.hidden, h.held), ('one', '/b', 'mine', 1, true));
    h
      ..take('/c', const Filled('two'))
      ..replace();
    expect((say.text, folder.text, h.aside, h.hidden), ('two', '/c', 'mine', 0));
    // Sent: what was put aside can still be had.
    say.clear();
    expect((h.inside, h.held, h.aside, HandedNote.of(h)), (false, false, 'mine', true));
    h.clear();
    expect((say.text, HandedNote.of(h)), ('mine', false));
    h.dispose();
    say.dispose();
    folder.dispose();
  });
}
