import 'package:axiom/host/proto.dart';
import 'package:axiom/host/session_model.dart';
import 'package:axiom/transcript/afterwards.dart';
import 'package:axiom/transcript/transcript_view.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../shot.dart';

/// One call: its id, its tool, what it is about, what it changed, and how it ended.
typedef Call = (String, String, Object?, String? changed, Outcome);

class Made {
  Made() {
    say([
      const SessionCreated('Cache', '/w'),
      const AgentAdded('a', 'Lead', Execution(harness: 'claude', model: 'claude-opus-5-5'), null),
    ]);
  }
  final m = SessionModel('s');
  var n = 0;
  AgentModel get agent => m.agents['a']!;
  void say(List<Body> all) => m.apply([for (final b in all) Event(++n, n, b)]);

  static Map<String, String>? _diff(String? path) =>
      path == null ? null : {'diff': '--- $path\n+++ $path\n@@ -1 +1 @@\n-x\n+y\n'};
  void begin(Call c) => say([ItemStarted(c.$1, 'r', 'a', ItemKind.tool, c.$2, c.$3)]);
  void end(Call c) => say([ItemEnded(c.$1, c.$5, '', _diff(c.$4))]);
  void run(List<Call> calls, {String id = 'r', Outcome as = Outcome.completed}) {
    say([RunStarted(id, 'a')]);
    for (final c in calls) {
      begin(c);
      end(c);
    }
    say([RunEnded(id, as, null)]);
  }

  String? get words => Afterwards.of(agent.items, 'r')?.words;
}

const ok = Outcome.completed;
Call edit(String id, String path, {Outcome as = ok}) => (id, 'Edit', {'file_path': path}, path, as);
Call bash(String id, String command, {Outcome as = ok}) =>
    (id, 'Bash', {'command': command}, null, as);

void main() {
  String? of(List<Call> calls) => (Made()..run(calls)).words;

  test('what ran after the last change, and how it came out', () {
    expect(
      of([
        bash('1', 'cargo check'),
        edit('2', 'a.rs'),
        bash('3', 'cargo test', as: Outcome.failed),
        edit('4', 'b.rs'),
        bash('5', 'cargo test'),
        bash('6', 'cargo clippy', as: Outcome.failed),
      ]),
      'Changed 2 files. After the last change it ran cargo test (no error), cargo clippy (failed).',
    );
  });

  test('nothing after it is said, whatever ran before', () {
    expect(
      of([bash('1', 'cargo test'), edit('2', 'a.rs'), edit('3', 'a.rs')]),
      'Changed 1 file. Nothing was run after the last change.',
    );
  });

  test('where no change is reported, nothing is claimed', () {
    expect(of([bash('1', 'cargo test')]), isNull);
    expect(of([edit('1', 'a.rs', as: Outcome.failed), bash('2', 'cargo test')]), isNull);
    expect(of(const []), isNull);
  });

  test('a command that began before the change had ended does not count', () {
    final m = Made()..say([const RunStarted('r', 'a')]);
    final change = edit('1', 'a.rs'), test = bash('2', 'cargo test');
    m
      ..begin(change)
      ..begin(test)
      ..end(change)
      ..end(test)
      ..say([const RunEnded('r', ok, null)]);
    expect(m.words, 'Changed 1 file. Nothing was run after the last change.');
  });

  test('other harnesses\' names, the background, and many commands', () {
    expect(
      of([
        ('1', 'file change', null, 'a.rs', ok),
        ('2', 'command', {'command': 'make'}, null, Outcome.interrupted),
      ]),
      endsWith('it ran make (stopped).'),
    );
    expect(
      of([
        edit('1', 'a.rs'),
        ('2', 'Bash', {'command': 'npm run dev', 'run_in_background': true}, null, ok),
      ]),
      endsWith('it ran npm run dev (in the background).'),
    );
    expect(
      of([edit('0', 'a.rs'), for (var i = 1; i <= 5; i++) bash('$i', 'c$i')]),
      endsWith('it ran 2 more, then c3 (no error), c4 (no error), c5 (no error).'),
    );
  });

  test('what hides in a command is seen', () {
    expect(of([edit('1', 'a.rs'), bash('2', 'echo \u202Eoops')]), isNot(contains('\u202E')));
  });

  testWidgets('it stands under a run that ended well, and goes when the next begins', (t) async {
    final m = Made()..run([edit('1', 'a.rs'), bash('2', 'cargo test')]);
    final canvas = AxColors.dark.canvas.fill;
    await mount(
      t,
      ColoredBox(color: canvas, child: TranscriptView(m.agent)),
      size: const Size(760, 220),
    );
    await t.pump();
    final line = find.textContaining('After the last change it ran cargo test (no error).');
    expect(line, findsOneWidget);
    await snap(t, 'afterwards');
    m.say([const RunStarted('r2', 'a')]);
    await t.pump();
    expect(line, findsNothing);
    m.say([const RunEnded('r2', ok, null)]);
    await t.pump();
    expect(line, findsNothing, reason: 'the last run changed nothing');
  });

  testWidgets('a run that failed says that instead', (t) async {
    final m = Made()..run([edit('1', 'a.rs')], as: Outcome.failed);
    await mount(t, TranscriptView(m.agent), size: const Size(760, 400));
    await t.pump();
    expect(find.textContaining('Changed 1 file'), findsNothing);
    expect(find.text('The run failed.'), findsOneWidget);
  });
}
