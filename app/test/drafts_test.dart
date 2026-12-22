import 'dart:convert';
import 'dart:io';
import 'dart:ui' show AppExitResponse;

import 'package:axiom/host/proto.dart';
import 'package:axiom/shell/drafts.dart';
import 'package:axiom/shell/drafts_file.dart';
import 'package:axiom/shell/new_session.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' show Asked, key, settled, working;
import 'shot.dart';

/// What is written and not sent, over the end of the window.
void main() {
  late Directory dir;
  late DraftsFile f;
  setUp(() {
    dir = Directory.systemTemp.createTempSync('axiom-drafts');
    f = DraftsFile('${dir.path}/data/drafts.json');
  });
  tearDown(() => dir.deleteSync(recursive: true));
  int now() => DateTime.now().millisecondsSinceEpoch;
  Kept k(String agent, String text, {int? at, String? said, String? key, bool away = false}) =>
      Kept('s', agent, text, at ?? now(), said: said, key: key, away: away);
  Map<String, String> words() => {for (final d in f.read().values) d.agent: d.text};
  List<String> beside() =>
      [for (final e in dir.listSync(recursive: true).whereType<File>()) e.path.split('/').last]
        ..sort();

  group('the file', () {
    test('what is kept is there again, for its person alone', () {
      expect(f.read(), isEmpty);
      f.put([k('a', 'one\n"two" ünï', said: 'x', key: 'k1'), Kept.start('Make it.', '/w', now())]);
      final all = f.read();
      final a = all[('s', 'a')]!, s = all[('', '')]!;
      expect([a.text, a.said, a.key], ['one\n"two" ünï', 'x', 'k1']);
      expect([s.text, s.folder, s.isStart], ['Make it.', '/w', true]);
      expect(beside(), ['drafts.json', 'drafts.json.lock']);
      if (!Platform.isWindows) {
        for (final p in [f.path, '${f.path}.lock']) {
          expect(File(p).statSync().mode & 0x1ff, 0x180, reason: p);
        }
      }
      // Sent, or emptied: nothing of it stays.
      f.put([k('a', ''), Kept.start(' ', '/w', now())]);
      expect(beside(), ['drafts.json.lock']);
    });

    test('of two windows the later counts, draft by draft', () {
      final t = now();
      f.put([k('a', 'old', at: t - 50), k('b', 'other')]);
      f.put([k('a', 'new', at: t - 10)]);
      expect(words(), {'a': 'new', 'b': 'other'});
      f.put([k('a', 'late', at: t - 40)]);
      expect(words(), {'a': 'new', 'b': 'other'}, reason: 'written before what is there');
      f.put([k('a', '', at: t - 40)]);
      expect(words(), {'a': 'new', 'b': 'other'}, reason: 'emptied before that');
    });

    test('a crash between writing and renaming leaves what was there', () {
      f.put([k('a', 'one')]);
      File('${f.path}.new').writeAsStringSync('{"v":1,"all":[{"sess');
      expect(words(), {'a': 'one'});
      f.put([k('b', 'two')]);
      expect(words(), {'a': 'one', 'b': 'two'});
      expect(beside(), ['drafts.json', 'drafts.json.lock']);
      if (Platform.isWindows) return;
      // One that was put there leads nowhere.
      final other = File('${dir.path}/other')..writeAsStringSync('mine');
      Link('${f.path}.new').createSync(other.path);
      f.put([k('c', 'three')]);
      expect([words().length, other.readAsStringSync()], [3, 'mine']);
    });

    test('what cannot be read is put aside, and is no crash', () {
      for (final bad in [
        '',
        'x',
        '[]',
        '{}',
        '{"v":2,"all":[]}',
        '{"v":1,"all":[{"session":"s"}]}',
        '{"v":1,"all":[{"session":1,"agent":"a","text":"t","at":1}]}',
        '{"v":1,"all":[],"start":{"text":"t"}}',
      ]) {
        File(f.path)
          ..createSync(recursive: true)
          ..writeAsStringSync(bad);
        expect(f.read(), isEmpty, reason: bad);
        expect([File(f.path).existsSync(), File('${f.path}.bad').readAsStringSync()], [false, bad]);
      }
      f.put([k('a', 'one')]);
      expect(words(), {'a': 'one'});
    });

    test('not too long, not too much, not for ever', () {
      f.put([k('a', 'x' * DraftsFile.each), k('b', 'é' * (DraftsFile.each ~/ 2 + 1))]);
      expect(words().keys, ['a']);
      // It has grown over it: a part would be taken for all of it.
      f.put([k('a', 'x' * (DraftsFile.each + 1))]);
      expect(words(), isEmpty);
      final at = now();
      f.put([
        for (var i = 0; i < 40; i++) k('$i', '$i '.padRight(DraftsFile.each, 'x'), at: at - i),
      ]);
      expect(words().keys, [for (var i = 0; i < 32; i++) '$i'], reason: 'the newest');
      f.remove();
      f.put([for (var i = 0; i < 300; i++) k('$i', 'x', at: at - i)]);
      expect(words(), hasLength(DraftsFile.count));
      f.put([k('z', 'x')], now: DateTime.now().add(DraftsFile.age + const Duration(hours: 1)));
      expect(words(), isEmpty);
      f.remove();
      expect(beside(), isEmpty);
    });
  });

  group('the drafts', () {
    testWidgets('are written a moment after the last change, and at once when left', (t) async {
      Future<void> passes(Duration d) async {
        await t.pump(d);
        // The writing is on another isolate.
        await t.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 300)));
        await t.pump();
      }

      final d = Drafts(f)..keep(true);
      final a = d.of('s', 'a')..text.text = 'o';
      await passes(const Duration(milliseconds: 300));
      a.text.text = 'one';
      await passes(const Duration(milliseconds: 300));
      expect(words(), isEmpty);
      await passes(const Duration(milliseconds: 300));
      expect(words(), {'a': 'one'});
      final at = f.read()[('s', 'a')]!.at;
      // The caret has only moved.
      a.text.selection = const TextSelection.collapsed(offset: 1);
      d.flushNow();
      expect(f.read()[('s', 'a')]!.at, at);
      await t.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Focus(focusNode: a.focus, child: const SizedBox()),
        ),
      );
      a.focus.requestFocus();
      await t.pump();
      a.text.text = 'one two';
      a.focus.unfocus();
      await passes(Duration.zero);
      expect(words(), {'a': 'one two'}, reason: 'the keyboard has gone elsewhere');
      // Who closes the window has not lost what was written this moment.
      a.text.text = 'one two three';
      await t.pumpWidget(const SizedBox());
      d.dispose();
      expect(words(), {'a': 'one two three'});
    });

    test('what was sent and not answered comes back, under its name', () {
      final d = Drafts(f)..keep(true);
      final name = d.of('s', 'a').keyFor('Do it.');
      d.of('s', 'b').keyFor('And this.');
      d.of('s', 'b').heard();
      d.dispose();
      final e = Drafts(f)..keep(true);
      final a = e.of('s', 'a');
      expect([a.text.text, a.unsure, e.of('s', 'b').text.text], ['Do it.', true, '']);
      expect(a.keyFor('Do it.'), name, reason: 'heard once');
      // The agent has it: nothing is to be said again.
      a.told((k) => k == 'another');
      expect(a.text.text, 'Do it.');
      a.told((k) => k == name);
      expect([a.text.text, a.unsure], ['', false]);
      e.dispose();
      expect(words(), isEmpty);
    });

    test('what was written while it was on its way comes back with it', () {
      var d = Drafts(f)..keep(true);
      var a = d.of('s', 'a');
      final name = a.keyFor('Do it.');
      a.text.text = 'And test it.';
      d.dispose();
      d = Drafts(f)..keep(true);
      a = d.of('s', 'a');
      expect(a.text.text, 'Do it.\n\nAnd test it.');
      a.told((k) => k == name);
      expect(a.text.text, 'And test it.', reason: 'only that was heard');
      // It came back, and was changed: what was taken out of it does not come again.
      a.keyFor('One and two.');
      a.back();
      a.text.text = 'One.';
      d.dispose();
      d = Drafts(f)..keep(true);
      expect(d.of('s', 'a').text.text, 'One.');
      d.dispose();
    });

    test('what was sent with something said about lines comes back once', () {
      final d = Drafts(f)..keep(true), a = d.of('s', 'a');
      a.text.text = 'Fix it.';
      a.keyFor('Fix it.\n\nOf a.rs:3: why?', box: 'Fix it.');
      d.flushNow();
      expect((Drafts(f)..keep(true)).of('s', 'a').text.text, 'Fix it.\n\nOf a.rs:3: why?');
      // What was written there since comes after it.
      a.text.text = 'And test it.';
      d.flushNow();
      expect(
        (Drafts(f)..keep(true)).of('s', 'a').text.text,
        'Fix it.\n\nOf a.rs:3: why?\n\nAnd test it.',
      );
    });

    test('the window goes while what was written before is on its way to the file', () async {
      final d = Drafts(f)..keep(true);
      d.of('s', 'a').text.text = 'one';
      final writing = d.flush();
      d.flushNow();
      expect(words(), {'a': 'one'}, reason: 'the process may end before the other isolate begins');
      d.of('s', 'a').text.text = 'one two';
      d.flushNow();
      await writing;
      expect(words(), {'a': 'one two'}, reason: 'what is older does not come back');
      d.dispose();
    });

    test('two isolates of one window write one after another', () async {
      final d = Drafts(f)..keep(true);
      for (var i = 0; i < 60; i++) {
        // Sent while it is written: it does not come back.
        d.of('s', 'sent').text.text = '$i';
        for (var n = 0; n < 20; n++) {
          d.of('s', 'l$n').text.text = '$i '.padRight(2000, 'x');
        }
        final writing = d.flush();
        await Future<void>.delayed(Duration(milliseconds: i % 6));
        d.of('s', 'sent').text.clear();
        d.of('s', 'now').text.text = '$i';
        d.flushNow();
        await writing;
        final all = words();
        expect([all.length, all['now'], all['l0']?.trimRight().split(' ').first], [21, '$i', '$i']);
      }
      d.dispose();
      expect(beside(), ['drafts.json', 'drafts.json.lock']);
    });

    test('of two windows', () {
      final one = Drafts(f)..keep(true), two = Drafts(f)..keep(true);
      one.of('s', 'a').text.text = 'of the one';
      two.of('s', 'b').text.text = 'of the other';
      one.flushNow();
      two.flushNow();
      one.of('s', 'a').text.text = 'of the one, more';
      two.dispose();
      one.dispose();
      expect(words(), {'a': 'of the one, more', 'b': 'of the other'});
    });

    test('turned off, nothing is written and nothing stays', () async {
      final d = Drafts(f)..keep(true);
      d.of('s', 'a').text.text = 'one';
      d.flushNow();
      File('${f.path}.bad').writeAsStringSync('older');
      d.keep(false);
      await d.flush();
      expect(beside(), isEmpty);
      d.of('s', 'a').text.text = 'two';
      d.flushNow();
      expect(beside(), isEmpty);
      // On again, it is kept from now on, with what is written already.
      d.of('s', 'b').text.text = 'three';
      d
        ..keep(true)
        ..flushNow();
      expect(words(), {'a': 'two', 'b': 'three'});
      d.dispose();
      // Off from the start: what another window wrote goes, and is not read.
      final off = Drafts(f)..keep(false);
      expect(off.of('s', 'a').text.text, '');
      await off.flush();
      expect(beside(), isEmpty);
      off.dispose();
    });
  });

  testWidgets('a window goes and another opens: all of it is there', (t) async {
    final prefs = ValueNotifier(const Prefs());
    addTearDown(prefs.dispose);
    Future<Asked> open({bool session = true}) async {
      final s = Asked()
        ..current = session ? working() : null
        ..connections = const [key];
      addTearDown(s.dispose);
      await mount(
        t,
        PrefsScope(
          prefs,
          child: Shell(s, kept: f, key: UniqueKey()),
        ),
        dpr: 1,
      );
      await settled(t);
      return s;
    }

    final box = find.byType(EditableText);
    String written(WidgetTester t) => t.widget<EditableText>(box.last).controller.text;
    await open();
    await t.enterText(box.last, 'And the documentation.');
    await t.tap(find.bySemanticsLabel('New session').first);
    await settled(t);
    await t.enterText(box.last, 'Something new.');
    await t.pumpWidget(const SizedBox());
    expect(f.read(), hasLength(2));

    await open();
    expect(written(t), 'And the documentation.');
    await t.tap(find.bySemanticsLabel('New session').first);
    await settled(t);
    expect(find.byType(StartPage), findsOneWidget);
    expect(written(t), 'Something new.');
    // Turned off while it is open: the words stay on the screen, the file goes.
    prefs.value = const Prefs(keepDrafts: false);
    await settled(t);
    await t.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 50)));
    expect(written(t), 'Something new.');
    await t.pumpWidget(const SizedBox());
    await t.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 50)));
    expect(beside(), isEmpty);
    await open();
    expect(written(t), '');
  });

  testWidgets('sent before the window went, and heard: it does not stand there again', (t) async {
    f.put([k('a', '', said: 'Make it.', key: 'k1', away: true)]);
    final m = working();
    final s = Asked()
      ..current = m
      ..connections = const [key];
    addTearDown(s.dispose);
    await mount(t, Shell(s, kept: f), dpr: 1);
    await settled(t);
    final box = find.byType(EditableText);
    expect(t.widget<EditableText>(box.last).controller.text, 'Make it.');
    m.apply([
      Event(m.seq + 1, 0, const ItemStarted('p1', 'r', 'a', ItemKind.prompt, '', null, key: 'k1')),
      Event(m.seq + 2, 0, const ItemEnded('p1', Outcome.completed, 'Make it.', null)),
    ]);
    await settled(t);
    expect(t.widget<EditableText>(box.last).controller.text, '');
  });

  testWidgets('what could not be said and was changed comes back as it was changed', (t) async {
    final s = Asked()
      ..current = working()
      ..connections = const [key]
      ..failsAt = 'prompt'
      ..failure = const Failed(1, 'internal', 'no');
    addTearDown(s.dispose);
    await mount(t, Shell(s, kept: f), dpr: 1);
    await settled(t);
    final box = find.byType(EditableText);
    await t.enterText(box.last, 'One and two.');
    await settled(t);
    await t.tap(find.byKey(const ValueKey('send')));
    await settled(t);
    expect(s.calls.last.first, 'prompt');
    expect(t.widget<EditableText>(box.last).controller.text, 'One and two.');
    await t.enterText(box.last, 'One.');
    await t.pumpWidget(const SizedBox());
    final d = Drafts(f)..keep(true);
    expect(d.of('s', 'a').text.text, 'One.');
    d.dispose();
  });

  testWidgets('when the window is left, hidden or closed, it is written then', (t) async {
    final s = Asked()
      ..current = working()
      ..connections = const [key];
    addTearDown(s.dispose);
    addTearDown(() => t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed));
    await mount(t, Shell(s, kept: f), dpr: 1);
    await settled(t);
    Future<void> write(String s) => t.enterText(find.byType(EditableText).last, s);
    await write('one');
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    await t.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 300)));
    expect(words(), {'a': 'one'});
    await write('two');
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    expect(words(), {'a': 'two'});
    t.binding
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await write('three');
    expect(await t.binding.handleRequestAppExit(), AppExitResponse.exit);
    expect(words(), {'a': 'three'});
  });

  testWidgets('what is too long to be kept is said', (t) async {
    final s = Asked()
      ..current = working()
      ..connections = const [key];
    addTearDown(s.dispose);
    await mount(t, Shell(s, kept: f), dpr: 1);
    await settled(t);
    const words = 'This is too long to be kept when the window closes.';
    await t.enterText(find.byType(EditableText).last, 'line of words\n' * 100);
    await settled(t);
    expect(find.text(words), findsNothing);
    await t.enterText(find.byType(EditableText).last, 'line of words\n' * 5000);
    await settled(t);
    expect(find.text(words), findsOneWidget);
    await snap(t, 'drafts-too-long');
  });

  test('it is JSON that a person can read', () {
    f.put([k('a', 'one', at: now())]);
    final j = jsonDecode(File(f.path).readAsStringSync()) as Map;
    expect([j['v'], (j['all'] as List).single['text']], [1, 'one']);
  });
}
