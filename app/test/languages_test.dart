import 'dart:math';

import 'package:axiom/patterns/highlight.dart';
import 'package:axiom/patterns/languages.dart';
import 'package:axiom/patterns/transcript_parts.dart';
import 'package:axiom/transcript/markdown.dart';
import 'package:axiom/transcript/transcript_view.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'shot.dart';

/// What is marked in [code], line by line, as `part:text`.
List<List<String>> marked(String name, String code) {
  final l = languageOf(name)!;
  var open = nothingOpen;
  return [
    for (final s in code.split('\n'))
      () {
        final out = <String>[];
        open = lex(l, s, open, (a, b, p) => out.add('${p.name}:${s.substring(a, b)}'));
        return out;
      }(),
  ];
}

void main() {
  test('what is open goes on over lines, and ends where it ends', () {
    expect(marked('rust', 'a /* one\n/* two */ still\nend */ let x'), [
      ['comment:/* one'],
      ['comment:/* two */ still'],
      ['comment:end */', 'keyword:let'],
    ]);
    // It does not nest in C.
    expect(marked('c', '/* one\n/* two */ int x'), [
      ['comment:/* one'],
      ['comment:/* two */', 'keyword:int'],
    ]);
    expect(marked('python', 'x = """a # no\ndef "b"\n""" # yes'), [
      ['string:"""a # no'],
      ['string:def "b"'],
      ['string:"""', 'comment:# yes'],
    ]);
    expect(marked('ts', 'const a = `x\n// no \${b}\n`; f()'), [
      ['keyword:const', 'string:`x'],
      ['string:// no \${b}'],
      ['string:`', 'call:f'],
    ]);
  });

  test('a string that does not go on ends with its line', () {
    expect(marked('js', "const a = 'open\nlet b"), [
      ['keyword:const', "string:'open"],
      ['keyword:let'],
    ]);
  });

  test('each language in its own way', () {
    expect(marked('rust', "fn f<'a>(c: &'a str) -> char { 'x' }").single, [
      'keyword:fn',
      'keyword:str',
      'keyword:char',
      "string:'x'",
    ]);
    expect(marked('rust', r"""let n = '\n'; r#"a "b" c"# 1..2 println!("x")""").single, [
      'keyword:let',
      r"string:'\n'",
      'string:r#"a "b" c"#',
      'number:1',
      'number:2',
      'call:println',
      'string:"x"',
    ]);
    expect(marked('sh', r'if [ $# -gt 0 ]; then echo "a b" # why').single, [
      'keyword:if',
      'number:0',
      'keyword:then',
      'string:"a b"',
      'comment:# why',
    ]);
    expect(marked('sql', "select a from t -- 'x'").single, [
      'keyword:select',
      'keyword:from',
      "comment:-- 'x'",
    ]);
    expect(marked('SQL', 'SELECT 1').single, ['keyword:SELECT', 'number:1']);
    expect(marked('yaml', 'run-on: "x" # c').single, ['call:run-on', 'string:"x"', 'comment:# c']);
    expect(marked('toml', 'name = "x"').single, ['call:name', 'string:"x"']);
    expect(marked('html', '<a href="x">b</a> <!-- c').single, [
      'keyword:a',
      'string:"x"',
      'keyword:a',
      'comment:<!-- c',
    ]);
    expect(marked('html', "<p>don't</p>").single, ['keyword:p', 'keyword:p']);
    expect(marked('yaml', "why: it isn't on # c").single, [
      'call:why',
      'keyword:on',
      'comment:# c',
    ]);
    expect(marked('json', '{"a": true, "b": -1.5e3}').single, [
      'string:"a"',
      'keyword:true',
      'string:"b"',
      'number:1.5e3',
    ]);
    expect(marked('dart', r"final s = r'\'; // c").single, [
      'keyword:final',
      r"string:r'\'",
      'comment:// c',
    ]);
  });

  test('by the word of a fence and by the name of a file', () {
    expect(languageOf('Rust,ignore')?.name, 'rust');
    expect(languageOf('ts {1,2}')?.name, 'typescript');
    expect(languageOf('brainwave'), isNull);
    expect(languageOfFile('a/b.test.TSX')?.name, 'typescript');
    expect(languageOfFile('x/Dockerfile.dev')?.name, 'dockerfile');
    expect(languageOfFile('Cargo.lock')?.name, 'toml');
    expect(languageOfFile('LICENSE'), isNull);
    expect(isPlain('text') && isPlain('a/b.log'), isTrue);
  });

  test('nothing is dropped, whatever comes, in any language', () {
    final r = Random(7);
    const bits = [
      '"', "'", '`', '"""', "'''", '/*', '*/', '//', '#', '--', '<!--', '-->', r'\', 'r#"', '"#', //
      '<', '</', '1.', '0x', 'é', '漢', '😀', ' ', '\t', 'if', 'A', '(', '!', ':', '=', '-', '.',
    ];
    final names = [
      'rust', 'dart', 'ts', 'py', 'go', 'kt', 'c', 'cs', 'swift', 'rb', 'php', 'sh', 'sql', //
      'json', 'yml', 'toml', 'html', 'css', 'docker',
    ];
    const c = AxColors.dark;
    for (var n = 0; n < 6000; n++) {
      final l = languageOf(names[n % names.length])!;
      final line = [for (var i = r.nextInt(14); i > 0; i--) bits[r.nextInt(bits.length)]].join();
      // Anything a line before it may have left, and what is nothing at all.
      final open = [0, 1, 2, 6, 1001, 1002, 9][r.nextInt(7)];
      final span = highlight(line, const TextStyle(), c, language: l, open: open);
      expect(span.toPlainText(), line, reason: '${l.name} $open');
    }
  });

  test('a megabyte in one line or in many is one pass', () {
    final l = languageOf('rust')!;
    for (final text in ['/*' * 500000, '"\\' * 500000, "'" * 1000000, 'a1(' * 330000]) {
      final w = Stopwatch()..start();
      lex(l, text, nothingOpen);
      expect(w.elapsedMilliseconds, lessThan(2000), reason: text.substring(0, 4));
    }
    final w = Stopwatch()..start();
    opens(l, List.filled(30000, 'let x = "a b c"; // and so on'));
    expect(w.elapsedMilliseconds, lessThan(2000));
  });

  Color? colourOf(WidgetTester t, String words) {
    Color? found;
    for (final w in t.widgetList<RichText>(find.byType(RichText))) {
      w.text.visitChildren((s) {
        if (s is TextSpan && s.text == words) found = s.style?.color;
        return true;
      });
    }
    return found;
  }

  testWidgets('a block of an answer, and a diff on both its sides', (t) async {
    const c = AxColors.dark;
    await mount(
      t,
      ColoredBox(
        color: c.canvas.fill,
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              const CodeBlock(
                Block(
                  BlockKind.code,
                  'def load(path):\n    """Reads it once,\n    if it is there."""\n'
                  '    with open(path) as f:  # closed by itself\n        return Cache(f.read())',
                  language: 'python',
                ),
              ),
              const SizedBox(height: 16),
              DiffLines(
                readDiffs(
                  '--- a.rs\n+++ a.rs\n@@ -1,3 +1,3 @@\n-/* old\n+// new\n return\n-*/ fn x\n+fn y\n',
                ).single.lines,
                path: 'a.rs',
              ),
            ],
          ),
        ),
      ),
      size: const Size(700, 420),
    );
    expect(colourOf(t, '    if it is there."""'), c.codeString);
    expect(colourOf(t, 'with'), c.codeKeyword);
    // What is there now is code; only what was there stood in the comment.
    expect(colourOf(t, 'return'), c.codeKeyword);
    expect(colourOf(t, '*/'), c.codeComment);
    await snap(t, 'languages');
  });

  testWidgets('what says that it is text has no colours', (t) async {
    await mount(t, const CodeBlock(Block(BlockKind.code, 'if this is 1', language: 'text')));
    expect(colourOf(t, 'if'), isNull);
    await mount(t, const CodeBlock(Block(BlockKind.code, 'if this is 1')));
    expect(colourOf(t, 'if'), AxColors.dark.codeKeyword);
  });
}
