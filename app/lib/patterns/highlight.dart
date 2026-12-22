import 'package:flutter/widgets.dart';

import '../ui/tokens.dart';
import 'languages.dart';

// Where the language is not known: a single-pass scanner good enough for any brace language. As the
// languages' own (languages.dart), it never throws and never drops a character (tested).
final _re = RegExp(
  r'''(//.*|#(?=\s).*)|("(?:\\.|[^"\\])*"?|'(?:\\.|[^'\\])*'?|`(?:\\.|[^`\\])*`?)|'''
  r'\b(async|await|break|case|catch|class|const|continue|def|else|enum|export|extends|final|fn|for|'
  r'from|func|if|impl|import|in|interface|let|match|mut|new|null|pub|return|self|static|struct|'
  r'switch|this|throw|true|false|try|type|use|using|var|while|yield)\b|'
  r'\b(\d[\d_.xA-Fa-f]*)\b|\b([A-Z]\w*)\b|\b([a-z_]\w*)(?=\()',
);

Color _of(AxColors c, Part p) => switch (p) {
  Part.comment => c.codeComment,
  Part.string => c.codeString,
  Part.keyword => c.codeKeyword,
  Part.number => c.codeNumber,
  Part.type => c.codeType,
  Part.call => c.codeCall,
};

/// A line of code in its colours. [open]: what the lines before it left open ([opens]).
TextSpan highlight(
  String line,
  TextStyle base,
  AxColors c, {
  Language? language,
  int open = nothingOpen,
}) {
  final out = <TextSpan>[];
  var p = 0;
  void part(int from, int to, Part what) {
    if (from > p) out.add(TextSpan(text: line.substring(p, from)));
    out.add(
      TextSpan(
        text: line.substring(from, to),
        style: TextStyle(color: _of(c, what)),
      ),
    );
    p = to;
  }

  if (language != null) {
    lex(language, line, open, part);
  } else {
    for (final m in _re.allMatches(line)) {
      part(
        m.start,
        m.end,
        m[1] != null
            ? Part.comment
            : m[2] != null
            ? Part.string
            : m[3] != null
            ? Part.keyword
            : m[4] != null
            ? Part.number
            : m[5] != null
            ? Part.type
            : Part.call,
      );
    }
  }
  if (p < line.length) out.add(TextSpan(text: line.substring(p)));
  return TextSpan(style: base.ink(c.codePlain), children: out);
}
