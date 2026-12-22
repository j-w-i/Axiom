/// What a link of an answer is, and what a person is shown of it before anything opens (SI-15, T23).
library;

import 'package:flutter/widgets.dart';

import 'inline.dart';
import 'safe_text.dart';

/// Somewhere a link leads: an address of the web, or a file of the session's folder.
sealed class Link {
  const Link(this.words);

  /// What is written for it.
  final String words;
}

class FileLink extends Link {
  const FileLink(super.words, this.path, this.line);
  final String path;
  final int? line;
}

class WebLink extends Link {
  const WebLink(super.words, this.address, this.host);

  /// As it is asked for, and whose it is.
  final String address, host;

  /// This computer's own.
  bool get here => host == 'localhost' || host.endsWith('.localhost') || _loopback.hasMatch(host);
  static final _loopback = RegExp(r'^(127\.\d+\.\d+\.\d+|\[?::1\]?)$');

  int? get port => Uri.tryParse(address)?.port;

  /// The address as a person reads it: what is spelled out in it is written, what cannot be seen is
  /// shown, and nothing is left out. In three parts, the middle one its host.
  (String, String, String) get parts {
    var all = address;
    try {
      all = Uri.decodeFull(address);
    } on Object {
      // Not everything after a percent sign is a letter: then it is shown as it stands.
    }
    // After the slashes: a short name can stand in `https` as well.
    final shown = literal(all);
    final of = shown.toLowerCase().indexOf(literal(host).toLowerCase(), shown.indexOf('//') + 2);
    if (of < 0) return (shown, '', '');
    final end = of + literal(host).length;
    return (shown.substring(0, of), shown.substring(of, end), shown.substring(end));
  }

  /// What somebody should look at before it is opened.
  List<String> get warnings {
    final named = _named(words);
    String bare(String h) => h.toLowerCase().replaceFirst('www.', '');
    return [
      if (named != null && bare(named) != bare(host))
        'Its words name ${oneLine(literal(named), 80)}, and it leads to ${oneLine(literal(host), 80)}.',
      if (host.runes.any((r) => r > 127) || host.contains('%') || host.contains('xn--'))
        'The name is not in plain letters: it can look like another one.',
      if (!here && _number.hasMatch(host)) 'It is a bare number, and not a name.',
      if (!here && address.toLowerCase().startsWith('http:'))
        'It is not encrypted: others on the way can read and change it.',
    ];
  }

  static final _number = RegExp(
    r'^(\[.*\]|(0x[0-9a-f]+|\d+)(\.(0x[0-9a-f]+|\d+))*)$',
    caseSensitive: false,
  );

  /// The computer that words name, if they look like an address.
  static String? _named(String words) => RegExp(
    r'^\s*(?:https?://)?((?:[\p{L}\p{N}-]+\.)+[\p{L}]{2,})(?::\d+)?(?:[/?#]\S*)?\s*$',
    caseSensitive: false,
    unicode: true,
  ).firstMatch(words)?[1];
}

/// The host refuses the same, and is asked; what it would refuse is not drawn as a link.
final _web = RegExp(r'^https?://([^/?#\\@\s]+)([/?#][^\\\s]*)?$', caseSensitive: false);

/// Where [url] leads, written as [words]. [root]: the session's folder. Null: nowhere that opens.
Link? linkOf(String url, String words, {String? root}) {
  final u = url.trim();
  if (_web.firstMatch(u) case final m?) {
    final at = m[1]!;
    // Without its port; an address in brackets has colons of its own.
    final host = at.startsWith('[') ? at.substring(0, at.indexOf(']') + 1) : at.split(':').first;
    if (host.isEmpty || u.length > 4096 || visible(u) != u) return null;
    return WebLink(words, u, host.toLowerCase());
  }
  if (root == null) return null;
  var path = u;
  if (path.startsWith('file://')) {
    path = path.substring(7);
    if (path.startsWith('localhost/')) path = path.substring(9);
    try {
      path = Uri.decodeFull(path);
    } on Object {
      return null;
    }
  }
  if (path.startsWith('/') || RegExp(r'^[A-Za-z]:[\\/]').hasMatch(path)) {
    final folder = root.endsWith('/') ? root : '$root/';
    if (!path.startsWith(folder)) return null;
    path = path.substring(folder.length);
  }
  if (pathIn(path) case (final p, final line)) return FileLink(words, p, line);
  return null;
}

/// Somebody pressed a link, there on the screen; with [asks], for what else can be done with it.
typedef LinkPressed = void Function(Link link, Rect at, {bool asks});

/// Who takes the links under it. Without one, they are words.
class LinkScope extends InheritedWidget {
  const LinkScope({required this.root, required this.onLink, required super.child, super.key});
  final String? root;
  final LinkPressed onLink;

  static LinkScope? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<LinkScope>();

  @override
  bool updateShouldNotify(LinkScope old) => old.root != root;
}
