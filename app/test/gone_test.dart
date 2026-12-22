import 'dart:async';

import 'package:axiom/host/gone.dart';
import 'package:axiom/shell/gone.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/ui/controls.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'sessions_test.dart' show Hosted;
import 'shot.dart';

class Deletes extends Hosted {
  final asked = <(String, String, bool, bool)>[];
  final answers = <Object>[];
  Completer<void>? gate;
  @override
  Future<Deleted> delete(
    String session,
    String title, {
    bool stop = false,
    bool lose = false,
  }) async {
    asked.add((session, title, stop, lose));
    await gate?.future;
    final a = answers.removeAt(0);
    if (a is! Deleted) throw a;
    if (a.gone) {
      rows.remove(session);
      show();
    }
    return a;
  }
}

void main() {
  Future<Deletes> shell(
    WidgetTester t, {
    AxTheme theme = const AxTheme(),
    Size size = const Size(1100, 760),
    double textScale = 1,
  }) async {
    final s = Deletes()
      ..add('s1', 'Lamp')
      ..add('s2', 'The retry of the socket', created: 2)
      ..show();
    addTearDown(s.dispose);
    final prefs = ValueNotifier(const Prefs());
    addTearDown(prefs.dispose);
    await mount(
      t,
      PrefsScope(prefs, child: Shell(s)),
      size: size,
      theme: theme,
      textScale: textScale,
    );
    return s;
  }

  Finder key(String label) => find.byWidgetPredicate((w) => w is AxButton && w.label == label);
  Future<void> settle(WidgetTester t) async {
    await t.pump();
    await t.pump(const Duration(seconds: 1));
  }

  Future<void> ask(WidgetTester t) async {
    await t.tap(find.text('The retry of the socket'), buttons: kSecondaryButton);
    await settle(t);
    await snap(t, 'delete-menu');
    await t.tap(find.text('Delete…'));
    await settle(t);
  }

  const first = Deleted(
    works: true,
    only: [OnlyIn('a', 'Lead', 3), OnlyIn('b', 'Reviewer', 1), OnlyIn('c', 'Helper', null)],
  );

  testWidgets('it is asked, then what is lost, and then it is gone', (t) async {
    final sem = t.ensureSemantics();
    final s = await shell(t);
    await ask(t);
    expect(find.text('Delete “The retry of the socket”?'), findsOneWidget);
    await snap(t, 'delete-session');
    // The Enter that chose it in the menu is no yes: the keyboard is on Cancel.
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(t);
    expect((s.asked.length, find.byType(DeleteSession).evaluate().length), (0, 0));

    await ask(t);
    s.answers.addAll([first, const Deleted(gone: true)]);
    await t.tap(key('Delete'));
    await t.pump();
    await t.pump();
    // A second press of the same place is no yes to what came after it.
    await t.tapAt(t.getCenter(key('Stop and delete')));
    await t.pump();
    expect(s.asked, [('s2', 'The retry of the socket', false, false)]);
    await settle(t);
    expect(find.textContaining('3 files or folders are in Lead’s copy only'), findsOneWidget);
    expect(find.textContaining('One file or folder is in Reviewer’s copy only'), findsOneWidget);
    expect(find.textContaining('in Helper’s copy only cannot be told'), findsOneWidget);
    await snap(t, 'delete-asks');
    await t.sendKeyEvent(LogicalKeyboardKey.tab);
    await t.pump();
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(t);
    expect(s.asked.last, ('s2', 'The retry of the socket', true, true));
    expect(find.byType(DeleteSession), findsNothing);
    expect(find.text('The retry of the socket'), findsNothing);
    sem.dispose();
  });

  testWidgets('while it is deleted nothing else is done, and what fails is said', (t) async {
    final s = await shell(t);
    await ask(t);
    s
      ..answers.add(const Failed(0, 'busy', 'something in it does not end; try again'))
      ..gate = Completer();
    await t.tap(key('Delete'));
    await t.pump();
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await t.tapAt(const Offset(5, 5));
    await t.pump();
    expect(key('Deleting'), findsOneWidget);
    s.gate!.complete();
    s.gate = null;
    await settle(t);
    expect(find.textContaining('Not deleted: '), findsOneWidget);
    expect(find.text('The retry of the socket').hitTestable(), findsNothing);
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(t);
    expect(find.byType(DeleteSession), findsNothing);
    expect(s.sessions.length, 2);
  });

  testWidgets('one that is open and deleted elsewhere is left, and that is said', (t) async {
    final s = await shell(t);
    s.onDeleted!('s2', 'The retry of the socket');
    await settle(t);
    expect(find.text('“The retry of the socket” was deleted in another window'), findsOneWidget);
    await t.pump(const Duration(seconds: 16));
  });

  testWidgets('light, narrow and with large letters', (t) async {
    final s = await shell(
      t,
      theme: const AxTheme(colors: AxColors.light),
      size: const Size(900, 560),
      textScale: 1.5,
    );
    await ask(t);
    s.answers.add(first);
    await t.tap(key('Delete'));
    await settle(t);
    await snap(t, 'delete-large');
  });
}
