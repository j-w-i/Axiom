import 'package:axiom/host/link.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/shell/diagnostics.dart';
import 'package:axiom/shell/settings.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' show Asked, settled;
import 'shot.dart';

class Reports extends Asked {
  Report says = const Report('Axiom 0.0.1 on linux x86_64, up 61 s\n\nAll is well.\n');
  Object? broken;
  int asked = 0;
  @override
  Future<Report> report() async {
    asked++;
    if (broken case final e?) throw e;
    return says;
  }
}

void main() {
  Future<Reports> page(WidgetTester t, {double words = 1}) async {
    final s = Reports(), prefs = ValueNotifier(const Prefs());
    addTearDown(s.dispose);
    addTearDown(prefs.dispose);
    await mount(
      t,
      PrefsScope(
        prefs,
        child: Builder(
          builder: (context) => ColoredBox(
            color: Ax.of(context).colors.canvas.fill,
            child: SettingsPage(diagnostics: DiagnosticsPart(s)),
          ),
        ),
      ),
      size: const Size(760, 1300),
      dpr: 1,
      textScale: words,
    );
    await settled(t);
    return s;
  }

  testWidgets('it is asked for when somebody looks, and what is read is what is copied', (t) async {
    final copied = <String>[];
    t.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (c) async {
      if (c.method == 'Clipboard.setData') copied.add((c.arguments as Map)['text'] as String);
      return null;
    });
    final s = await page(t);
    expect(s.asked, 0);
    await t.tap(find.text('Diagnostics'));
    await settled(t);
    expect(find.text('All is well.'), findsOneWidget);
    s.says = const Report(
      'Axiom 0.0.1 on linux x86_64, up 61 s\n'
      'Windows and other clients: 1. Runs that are on: 0.\n'
      'Journal: 4096 bytes, 2 sessions, schema 7\n\n'
      '1 session cannot be read or written.\n'
      '  s_1: event 1 cannot be read\u202e\n\n'
      'Its log, last:\n  2026-12-22T04:00:00Z session s_1: event 1 cannot be read\n',
      wrong: [
        '1 session cannot be read or written. The others go on. Is the drive full, or does '
            'another program hold the journal?',
      ],
    );
    await t.tap(find.text('Refresh'));
    await settled(t);
    expect(find.text('All is well.'), findsNothing);
    expect(find.textContaining('Is the drive full'), findsOneWidget);
    await snap(t, 'diagnostics');
    await t.tap(find.text('Copy report'));
    await settled(t);
    expect(find.text('Copied'), findsOneWidget);
    expect(copied.single, isNot(contains('\u202e')));
    expect(find.text(copied.single.trimRight()), findsOneWidget);
    await t.tap(find.text('Refresh'));
    await settled(t);
    expect(find.text('Copy report'), findsOneWidget, reason: 'another is not copied yet');
  });

  testWidgets('a host that does not answer is said, and asked again', (t) async {
    final s = await page(t, words: 1.6);
    s.broken = const LinkClosed('the host went away');
    await t.ensureVisible(find.text('Diagnostics'));
    await t.tap(find.text('Diagnostics'));
    await settled(t);
    expect(find.text('the host went away'), findsOneWidget);
    expect(find.text('Copy report'), findsNothing);
    s.broken = null;
    await t.ensureVisible(find.text('Refresh'));
    await t.tap(find.text('Refresh'));
    await settled(t);
    expect(find.text('All is well.'), findsOneWidget);
  });
}
