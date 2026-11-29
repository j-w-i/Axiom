import 'package:axiom/host/proto.dart';
import 'package:axiom/host/session_model.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' show x;

/// Two runs, the second with words said meanwhile and a step before its answer.
List<Body> conversation() => [
  const SessionCreated('Fix the cache', '/w'),
  const AgentAdded('a', 'Lead', x, null, access: Access.ask),
  const RunStarted('r1', 'a'),
  ...said('p1', 'r1', 'Make the cache forget.'),
  ...answered('w1', 'r1', 'It forgets.'),
  const RunEnded('r1', Outcome.completed, null),
  const RunStarted('r2', 'a'),
  ...said('o1', 'r2', 'Reviewer has finished.', by: 'Reviewer'),
  ...said('p2', 'r2', 'Now the tests.'),
  ...answered('w2', 'r2', 'I look first.'),
  const ItemStarted('t', 'r2', 'a', ItemKind.tool, 'list', {}),
  const ItemEnded('t', Outcome.completed, '', null),
  ...said('p3', 'r2', 'All of them.'),
  ...answered('w3', 'r2', 'They pass.'),
  const RunEnded('r2', Outcome.completed, null),
  const AgentStateChanged('a', AgentPhase.done),
];
List<Body> said(String id, String run, String text, {String by = '', String agent = 'a'}) => [
  ItemStarted(id, run, agent, ItemKind.prompt, by, null),
  ItemEnded(id, Outcome.completed, text, null),
];
List<Body> answered(String id, String run, String text, {String agent = 'a'}) => [
  ItemStarted(id, run, agent, ItemKind.prose, '', null),
  ItemEnded(id, Outcome.completed, text, null),
];
SessionModel session(List<Body> all) =>
    SessionModel('s')..apply([for (final (n, b) in all.indexed) Event(n + 1, n, b)]);

void main() {
  // Axiom's own loop branched conversations (decision 0015, reversed by 0023); a session of before
  // is read as it was.
  group('a branch of before', () {
    AgentModel of(Branched from) => session([
      ...conversation(),
      AgentAdded('b', 'Lead 2', x, null, access: Access.ask, from: from),
      ...said('q', 'r9', 'Otherwise.', agent: 'b'),
    ]).agents['b']!;
    List<String> texts(AgentModel a) => [for (final i in a.items) i.plain];

    test('begins with what was shown before it', () {
      final b = of(const Branched('a', 'p2'));
      expect(texts(b), [
        'Make the cache forget.',
        'It forgets.',
        'Reviewer has finished.',
        'Branched from Lead',
        'Otherwise.',
      ]);
      expect(b.said, ['Otherwise.', 'Make the cache forget.']);
    });

    test('or with it', () {
      final b = of(const Branched('a', 'w1', kept: true));
      expect(texts(b).take(3), ['Make the cache forget.', 'It forgets.', 'Branched from Lead']);
    });

    test('leaves the other as it was, and takes nothing that comes after', () {
      final m = session([
        ...conversation(),
        const AgentAdded('b', 'Lead 2', x, null, from: Branched('a', 'p2')),
        const RunStarted('r3', 'a'),
        ...said('p4', 'r3', 'More.'),
      ]);
      expect(m.agents['a']!.items.length, 9);
      expect(m.agents['b']!.items.length, 4);
    });

    test('of what is not known begins empty', () {
      expect(of(const Branched('z', 'p2')).items.map((i) => i.id), ['q']);
      expect(of(const Branched('a', 'z')).items.map((i) => i.id), ['q']);
    });
  });
}
