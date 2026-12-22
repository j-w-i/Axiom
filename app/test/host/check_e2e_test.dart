import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:axiom/host/host_store.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/shell/check.dart';
import 'package:flutter_test/flutter_test.dart';

import 'e2e_test.dart' show fakeAgent, hostBinary;

/// A check of one agent's work by another, through the real host: both are programs of the test's
/// own that play a script.
void main() {
  testWidgets('what one did is given to another, and what that finds is read', (t) async {
    await t.runAsync(() async {
      expect(File(hostBinary).existsSync(), isTrue, reason: 'cargo build -p axiom-host first');
      final dir = Directory(Directory.systemTemp.createTempSync('ax').resolveSymbolicLinksSync());
      Directory made(String d) => Directory('${dir.path}/$d')..createSync(recursive: true);
      final work = made('w');
      void git(List<String> args) {
        final r = Process.runSync('git', [
          for (final c in ['user.name=t', 'user.email=t@example.com', 'commit.gpgsign=false']) ...[
            '-c',
            c,
          ],
          ...args,
        ], workingDirectory: work.path);
        expect(r.exitCode, 0, reason: '${r.stderr}');
      }

      git(['init', '-q', '-b', 'main']);
      File('${work.path}/a.txt').writeAsStringSync('one\n');
      git(['add', '-A']);
      git(['commit', '-q', '-m', 'first']);
      File('${work.path}/a.txt').writeAsStringSync('one\ntwo\n');
      // Each says [words] and is done.
      String program(String name, String words) {
        final at = made(name).path;
        File(fakeAgent).copySync('$at/$name');
        Map<String, Object?> hear(String method) => {
          'hear': {'method': method},
        };
        Map<String, Object?> say(int id, Map<String, Object?> result) => {
          'say': {'jsonrpc': '2.0', 'id': id, 'result': result},
        };
        File('$at/script.jsonl').writeAsStringSync(
          [
            hear('initialize'),
            say(0, {'protocolVersion': 1, 'agentCapabilities': <String, Object?>{}}),
            hear('session/new'),
            say(1, {'sessionId': 's1'}),
            hear('session/prompt'),
            {
              'say': {
                'jsonrpc': '2.0',
                'method': 'session/update',
                'params': {
                  'sessionId': 's1',
                  'update': {
                    'sessionUpdate': 'agent_message_chunk',
                    'content': {'type': 'text', 'text': words},
                  },
                },
              },
            },
            say(2, {'stopReason': 'end_turn'}),
          ].map(json.encode).join('\n'),
        );
        return '$at/$name';
      }

      final paths = HostPaths('${dir.path}/d');
      final host = await Process.start(
        hostBinary,
        const [],
        environment: {'AXIOM_DATA': paths.data, 'HOME': made('home').path},
      );
      unawaited(host.stderr.drain<void>());
      await host.stdout.first;
      final s = HostStore(paths: paths, binary: null, spawn: false);
      try {
        await s.start();
        Future<void> until(bool Function() f, String what) async {
          final end = DateTime.now().add(const Duration(seconds: 20));
          while (!f()) {
            expect(DateTime.now().isBefore(end), isTrue, reason: '$what: too long');
            await Future<void>.delayed(const Duration(milliseconds: 10));
            await t.pump();
          }
        }

        final id = await s.create('S', workspace: work.path);
        await s.open(id);
        final m = s.current!;
        Future<String> runs(String name, String words, String told) async {
          final h = await s.setProgram(
            name: name,
            path: program(name, words),
            args: const [],
            vars: const [],
          );
          final a = await s.addAgent(id, name, Execution(harness: h), Access.ask, trust: true);
          await s.prompt(id, a, told);
          await until(() => m.requests.isNotEmpty, 'its start is asked about');
          await s.answer(id, m.requests.values.single.opened, Answer.once);
          await until(() => m.agents[a]!.ended == Outcome.completed, name);
          return a;
        }

        final lead = await runs('lead', 'Done.', 'Add a second line.');
        final all = Checks(m, lead);
        final c = await s.changes(id);
        final w = Work(lead, 'lead', Work.toldTo(m.agents[lead]!), c.diff, [
          for (final f in c.files) f.path,
        ], repository: c.shown ?? '');
        final told = w.text('');
        expect(told, contains('Its person said:\n    Add a second line.\n'));
        expect(told, contains('\n    +two\n'));
        await runs('second', 'I read it.\n\na.txt:2: it is not a number\n', told);
        final f = all.of(c.shown ?? '').single.found.single;
        expect([f.path, f.place, f.words], ['a.txt', 'line 2', 'it is not a number']);
        expect(f.about!.lines.single.text, 'two');
        // It is found again by who opens the session anew.
        final again = Checks(m, lead);
        expect(again.of(c.shown ?? '').single.found, hasLength(1));
        all.dispose();
        again.dispose();
      } finally {
        s.dispose();
        host.kill(ProcessSignal.sigkill);
        await host.exitCode;
        dir.deleteSync(recursive: true);
      }
    });
  }, skip: Platform.isWindows);
}
