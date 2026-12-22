import 'package:axiom/host/proto.dart';
import 'package:axiom/shell/folder.dart';
import 'package:axiom/shell/link_area.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/transcript/links.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' hide main;
import 'git_test.dart' show press;
import 'shot.dart';

/// The pieces of what is said that can be pressed, or are heard as links.
List<TextSpan> spans(WidgetTester t, {bool heard = false}) {
  final out = <TextSpan>[];
  for (final r in t.widgetList<RichText>(find.byType(RichText))) {
    r.text.visitChildren((s) {
      if (s is TextSpan) {
        final heardAs = s.semanticsLabel?.endsWith(', link') ?? false;
        if (heard ? heardAs : s.recognizer != null) out.add(s);
      }
      return true;
    });
  }
  return out;
}

Future<Asked> said(
  WidgetTester t,
  String words, {
  void Function(Asked)? set,
  Size size = const Size(1000, 760),
  double scale = 1,
}) async {
  addTearDown(LinkArea.trusted.clear);
  final m = working();
  m.apply([
    const Event(80, 80, ItemStarted('l', 'r', 'a', ItemKind.prose, '', null)),
    Event(81, 81, ItemEnded('l', Outcome.completed, words, null)),
  ]);
  final s = Asked()
    ..current = m
    ..connections = const [key];
  set?.call(s);
  addTearDown(s.dispose);
  final p = ValueNotifier(const Prefs());
  addTearDown(p.dispose);
  await mount(
    t,
    PrefsScope(p, child: Shell(s)),
    size: size,
    dpr: 1,
    textScale: scale,
  );
  await settled(t);
  return s;
}

/// Presses the words of a link as a hand does.
Future<void> on(WidgetTester t, String words, {int buttons = kPrimaryButton}) async {
  final at = t.getRect(find.textContaining(words, findRichText: true).last);
  final p = t.renderObject(find.textContaining(words, findRichText: true).last);
  // Where the words stand in their line.
  final r = p as dynamic;
  final text = (r.text as InlineSpan).toPlainText(includeSemanticsLabels: false);
  final i = text.indexOf(words);
  final box = (r.getBoxesForSelection(
    TextSelection(baseOffset: i, extentOffset: i + words.length),
  ) as List<TextBox>).first;
  await t.tapAt(at.topLeft + box.toRect().center, buttons: buttons);
  await settled(t);
  // What has just come lets nothing through at once.
  await settled(t);
}

void main() {
  testWidgets('a link shows where it leads, and opens when that is said', (t) async {
    final s = await said(
      t,
      'It is in [the guide](https://docs.example.com/a%20b/caf%C3%A9?q=1#part), as said.',
    );
    s.calls.clear();
    await on(t, 'the guide');
    expect(find.text('This link leads to'), findsOneWidget);
    expect(
      find.text('https://docs.example.com/a b/café?q=1#part', findRichText: true),
      findsOneWidget,
    );
    expect(s.calls, isEmpty, reason: 'nothing opens by itself');
    await snap(t, 'link');
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await settled(t);
    expect(find.text('This link leads to'), findsNothing);
    expect(s.calls, isEmpty);
    await on(t, 'the guide');
    await press(t, find.text('Do not ask for docs.example.com again in this window'));
    await press(t, find.text('Open in browser'));
    expect(s.calls, [
      ['link', 'https://docs.example.com/a%20b/caf%C3%A9?q=1#part'],
    ]);
    expect(find.text('This link leads to'), findsNothing);
    // Not asked again of this host; what goes wrong is said there.
    s
      ..calls.clear()
      ..failure = const Failed(1, 'bad_request', 'xdg-open is not in any of the folders');
    await on(t, 'the guide');
    expect(s.calls.length, 1);
    expect(find.text('xdg-open is not in any of the folders'), findsOneWidget);
  });

  testWidgets('one that looks like another says so', (t) async {
    await said(t, 'See [https://bank.example/login](http://203.0.113.7/login) now.');
    await on(t, 'https://bank.example/login');
    expect(find.text('Its words name bank.example, and it leads to 203.0.113.7.'), findsOneWidget);
    expect(find.text('It is a bare number, and not a name.'), findsOneWidget);
    expect(find.textContaining('not encrypted'), findsOneWidget);
    await snap(t, 'link-warned');
  });

  testWidgets('one that is odd is asked about, whatever was said of its host', (t) async {
    final s = await said(t, 'See [bank.example](https://docs.example.com/login) now.');
    LinkArea.trusted.add('docs.example.com');
    s.calls.clear();
    await on(t, 'bank.example');
    expect(find.text('This link leads to'), findsOneWidget);
    expect(s.calls, isEmpty);
  });

  testWidgets('what cannot be opened is words, with where it says it leads', (t) async {
    await said(
      t,
      'A [file](file:///etc/passwd), [mail](mailto:a@example.com), [code](vscode://x), '
      '[part](#part), [share](smb://host/x) and [who](https://me@evil.example/).',
    );
    expect(spans(t), isEmpty);
    expect(spans(t, heard: true), isEmpty);
    expect(find.textContaining('mail (mailto:a@example.com)', findRichText: true), findsOneWidget);
    expect(find.textContaining('part,', findRichText: true), findsOneWidget);
    await snap(t, 'link-words');
  });

  testWidgets('files of the folder open beside, however they are written', (t) async {
    final s = await said(
      t,
      'In [one](/w/lib/a.dart:3), [two](file:///w/lib/b%20c.dart), `lib/a.dart:7`, `/w/lib/a.dart` '
      'and not `/x/lib/a.dart`.\n\n| Where |\n|---|\n| [cell](lib/a.dart) |',
      set: (s) => s.contents = const {
        'lib/a.dart': FileText('lib/a.dart', digest: 'd', text: 'a\nb\nc\nd\ne\nf\ng\nh\n'),
      },
    );
    expect(spans(t).map((s) => s.text), ['one', 'lib/a.dart:7', '/w/lib/a.dart', 'cell']);
    await on(t, 'one');
    expect(s.calls.last, ['read', 'lib/a.dart']);
    expect(find.byType(FileReader), findsOneWidget);
  });

  testWidgets('what an agent serves opens in its own browser', (t) async {
    final s = await said(
      t,
      'It runs at http://localhost:5173/app now.',
      set: (s) => s.running = const [
        JobInfo(
          's',
          'a',
          0,
          'dsh',
          processes: [
            ProcessInfo(4, 'node', ports: [5173]),
          ],
        ),
      ],
    );
    await on(t, 'http://localhost:5173/app');
    await settled(t);
    expect(find.textContaining('not encrypted'), findsNothing);
    await snap(t, 'link-served');
    s.calls.clear();
    await press(t, find.text('Open in Lead\'s browser'));
    expect(s.calls.first, ['open page', 's', 'a', 5173]);
    expect(s.calls.where((c) => c.first == 'link'), isEmpty);
  });

  testWidgets('by the keyboard they are listed over the message; by the other button, copied', (
    t,
  ) async {
    final copied = <String>[];
    t.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (c) async {
      if (c.method == 'Clipboard.setData') copied.add((c.arguments as Map)['text'] as String);
      return null;
    });
    await said(t, 'See [the docs](https://example.com/x) and `lib/a.dart:3`.');
    final hand = await t.createGesture(kind: PointerDeviceKind.mouse);
    await hand.addPointer(location: Offset.zero);
    addTearDown(hand.removePointer);
    await hand.moveTo(t.getCenter(find.textContaining('the docs', findRichText: true)));
    await settled(t);
    await press(t, find.text('2 links'));
    await settled(t);
    await snap(t, 'link-list');
    await press(t, find.bySemanticsLabel('the docs'));
    await settled(t);
    expect(find.text('This link leads to'), findsOneWidget);
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await settled(t);
    await on(t, 'the docs', buttons: kSecondaryButton);
    await press(t, find.bySemanticsLabel('Copy address'));
    expect(copied, ['https://example.com/x']);
  });

  for (final (size, scale) in [(const Size(760, 520), 2.0), (const Size(440, 520), 1.0)]) {
    testWidgets('a long one fits ${size.width.round()} wide at $scale', (t) async {
      await said(
        t,
        'See [https://bank.example/](http://203.0.113.7/${'a-long-way/' * 60}).',
        size: size,
        scale: scale,
      );
      await on(t, 'https://bank.example/');
      expect(t.takeException(), isNull);
      expect(find.textContaining('a-long-way/' * 60, findRichText: true), findsOneWidget);
      // It comes with its beginning in sight, where the host is, and not with its keys.
      expect(find.text('This link leads to').hitTestable(), findsOneWidget);
      await t.ensureVisible(find.text('Open in browser'));
      await settled(t);
      expect(find.text('Open in browser').hitTestable(), findsOneWidget);
      await snap(t, 'link-${size.width.round()}');
    });
  }

  test('where a link leads', () {
    String? to(String url, {String words = 'x'}) => switch (linkOf(url, words, root: '/w')) {
      WebLink(:final host, :final address) => '$host $address',
      FileLink(:final path, :final line) => '$path ${line ?? ''}'.trim(),
      null => null,
    };
    expect(to('https://Example.com:8080/A?b#c'), 'example.com https://Example.com:8080/A?b#c');
    expect(to('http://[::1]:80/'), '[::1] http://[::1]:80/');
    expect(to('https://example.com?q'), 'example.com https://example.com?q');
    expect(to('file:///w/lib/a.dart#L7'), 'lib/a.dart 7');
    expect(to('/w/lib/a.dart'), 'lib/a.dart');
    for (final no in [
      'https://',
      'https:///x',
      'https:example.com',
      r'https:\\example.com',
      r'https://example.com\@evil.example',
      'https://a@example.com/',
      'https://a:b@example.com/',
      'https://example.com/a b',
      'https://exam\u200Bple.com/',
      'javascript:alert(1)',
      'data:text/html,x',
      'ftp://example.com/',
      '/etc/passwd',
      '/w2/a.dart',
      '/w/../etc/a.conf',
      'file:///w/../etc/a.conf',
      '#part',
      '',
    ]) {
      expect(to(no), isNull, reason: no);
    }
    List<String> warned(String url, String words) => (linkOf(url, words)! as WebLink).warnings;
    expect(warned('https://example.com/', 'example.com/x'), isEmpty);
    expect(warned('https://www.example.com/', 'https://example.com'), isEmpty);
    expect(warned('https://example.com/', 'version 1.2'), isEmpty);
    expect(
      warned('https://evil.example/', 'Example.com').single,
      contains('leads to evil.example'),
    );
    expect(warned('https://xn--80ak6aa92e.com/', 'x').single, contains('plain letters'));
    expect(warned('https://\u0430pple.com/', 'x').single, contains('plain letters'));
    // A browser reads what is spelled out in it as well.
    expect(warned('https://example.com%E2%80%A4evil.example/', 'x').single, contains('plain'));
    // The name that stands out is the name, and not a letter of `https`.
    expect((linkOf('https://s/x', 'x')! as WebLink).parts, ('https://', 's', '/x'));
    expect(warned('http://127.0.0.1:3000/', 'x'), isEmpty);
    expect(warned('https://0x7f.1/', 'x').single, contains('bare number'));
    expect(warned('https://3405803783/', 'x').single, contains('bare number'));
  });
}
