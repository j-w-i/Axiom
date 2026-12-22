import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:axiom/host/host_store.dart';
import 'package:axiom/host/proto.dart';
import 'package:flutter_test/flutter_test.dart';

import 'e2e_test.dart' show fakeAgent, hostBinary;

/// Earlier conversations, from the program's file to the screen's model, through the real host. Its
/// home is this test's own: no real one is read, and no real harness is started.
void main() {
  testWidgets('one is looked for, brought in, opened, and here once', (t) async {
    await t.runAsync(() async {
      expect(File(hostBinary).existsSync(), isTrue, reason: 'cargo build -p axiom-host first');
      final dir = Directory(Directory.systemTemp.createTempSync('ax').resolveSymbolicLinksSync());
      Directory made(String d) => Directory('${dir.path}/$d')..createSync(recursive: true);
      final work = made('w').path, bin = made('bin').path;
      final kept = made('home/.claude/projects/${work.replaceAll(RegExp('[^A-Za-z0-9]'), '-')}');
      File(fakeAgent).copySync('$bin/claude');
      File('${kept.path}/c1.jsonl').writeAsStringSync(
        [
          {
            'type': 'user',
            'cwd': work,
            'timestamp': '2026-11-02T10:00:00Z',
            'message': {'content': 'Mend the parser'},
          },
          {
            'type': 'assistant',
            'timestamp': '2026-11-02T10:01:00Z',
            'message': {
              'model': 'm',
              'content': [
                {'type': 'text', 'text': 'It is **mended**.'},
              ],
            },
          },
        ].map(json.encode).join('\n'),
      );
      final paths = HostPaths('${dir.path}/d');
      final host = await Process.start(
        hostBinary,
        const [],
        environment: {'AXIOM_DATA': paths.data, 'HOME': '${dir.path}/home'},
      );
      unawaited(host.stderr.drain<void>());
      await host.stdout.first;
      final s = HostStore(paths: paths, binary: null, spawn: false);
      try {
        await s.start();
        // Named, so that no program of this computer is found.
        await s.setProgram(harness: 'claude', path: '$bin/claude', args: const [], vars: const []);
        final found = await s.earlier(work, 'claude');
        expect([for (final c in found.conversations) (c.id, c.title)], [('c1', 'Mend the parser')]);
        final came = await s.bring(work, 'claude', ['c1'], access: Access.work, trust: true);
        final id = came.single.session!;
        expect(s.sessions.map((x) => (x.id, x.title)), [(id, 'Mend the parser')]);
        await s.open(id);
        for (var n = 0; s.current?.brought == null && n < 200; n++) {
          await Future<void>.delayed(const Duration(milliseconds: 25));
        }
        final a = s.current!.agents.values.single;
        expect(
          [for (final i in a.items) (i.kind, i.elsewhere)],
          [(ItemKind.prompt, true), (ItemKind.prose, true), (ItemKind.notice, false)],
        );
        expect(s.current!.brought!.id, 'c1');
        expect((await s.original(id))!.state.name, 'same');
        final again = await s.bring(work, 'claude', ['c1'], access: Access.work, trust: true);
        expect((again.single.session, again.single.before), (id, true));
      } finally {
        s.dispose();
        host.kill(ProcessSignal.sigkill);
        await host.exitCode;
        dir.deleteSync(recursive: true);
      }
    });
    // A program that plays a script is put where its folder says, as on these two.
  }, skip: Platform.isWindows);
}
