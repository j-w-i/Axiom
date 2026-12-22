import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../host/host_store.dart';
import '../host/proto.dart';
import '../patterns/attached.dart';
import '../transcript/safe_text.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/tokens.dart';
import 'start.dart';

/// One thing that goes with what is being written.
class Enclosed {
  Enclosed._(this.name, {this.path, this.text, this.of});
  final String name;

  /// Where it is on this computer, or what was pasted, or neither: it was sent up before.
  final String? path, text;

  /// Lines of what was pasted: counted once.
  late final int lines = '\n'.allMatches(text ?? '').length + 1;

  /// What the host found it to be, once it has all of it.
  Attached? of;

  /// Why it is not there.
  String? problem;
  bool _wanted = true;
  Future<void> _going = Future.value();
  bool get going => of == null && problem == null;
}

/// What goes with one message. It is sent up as soon as it is chosen, so that sending does not wait.
class Enclosures extends ChangeNotifier {
  final _all = <Enclosed>[];
  List<Enclosed> get all => List.unmodifiable(_all);
  bool get isEmpty => _all.isEmpty;
  bool _gone = false;

  /// Text of so many characters is offered as a file when it is pasted.
  static const long = 32 * 1024;

  /// Folders that hold what signs a person in: nothing in them is attached by a slip of the hand.
  static const _kept = {'.ssh', '.aws', '.gnupg', '.kube', '.azure', '.docker', '.password-store'};

  void _tell() {
    if (!_gone) notifyListeners();
  }

  void files(HostStore store, Iterable<String> paths) {
    for (final p in paths) {
      final parts = p.split(RegExp(Platform.isWindows ? r'[/\\]' : '/'));
      _add(store, Enclosed._(parts.lastWhere((x) => x.isNotEmpty, orElse: () => p), path: p));
    }
  }

  void pasted(HostStore store, String text) =>
      _add(store, Enclosed._('Pasted text.txt', text: text));

  /// What came back with words that were taken back.
  void again(List<Attached> all) {
    for (final a in all) {
      if (_all.length < Attached.most && !_all.any((e) => e.of?.id == a.id)) {
        _all.add(Enclosed._(a.name, of: a));
      }
    }
    _tell();
  }

  void _add(HostStore store, Enclosed e) {
    // One more is there to say that it is not.
    if (_all.length > Attached.most) return;
    _all.add(e);
    if (_all.length > Attached.most) {
      e.problem = 'At most ${Attached.most} files go with one message.';
      return _tell();
    }
    retry(store, e);
  }

  /// Sends it up, again if it did not go.
  void retry(HostStore store, Enclosed e) {
    e.problem = null;
    e._going = _up(store, e);
    _tell();
  }

  Future<void> _up(HostStore store, Enclosed e) async {
    try {
      final Attached? is_;
      if (e.path case final path?) {
        if (path.split(RegExp(r'[/\\]')).any((n) => _kept.contains(n.toLowerCase()))) {
          throw const Failed(0, '', 'It is in a folder for keys, and is not attached.');
        }
        final file = File(path);
        if (await FileSystemEntity.type(path) != FileSystemEntityType.file) {
          throw const Failed(0, '', 'It is not a file.');
        }
        final from = await file.open();
        try {
          is_ = await store.attach(e.name, await from.length(), from.read, wanted: () => e._wanted);
        } finally {
          await from.close();
        }
      } else {
        final bytes = utf8.encode(e.text!);
        var at = 0;
        is_ = await store.attach(e.name, bytes.length, (n) async {
          final b = Uint8List.sublistView(bytes, at, min(at + n, bytes.length));
          at += b.length;
          return b;
        }, wanted: () => e._wanted);
      }
      e.of = is_;
      if (!e._wanted && is_ != null) unawaited(store.unattach(is_.id));
    } on FileSystemException catch (x) {
      e.problem = 'It could not be read: ${oneLine(literal(x.osError?.message ?? x.message), 80)}';
    } on Object catch (x) {
      // Its name stands before it already.
      final why = wordsOf(x), its = '${e.name}: ';
      e.problem = oneLine(literal(why.startsWith(its) ? why.substring(its.length) : why), 160);
    }
    _tell();
  }

  void remove(HostStore store, Enclosed e) {
    e._wanted = false;
    if (e.of case final a?) unawaited(store.unattach(a.id));
    _all.remove(e);
    _tell();
  }

  /// The names of [these], once all of them are up. Fails in words if one did not go.
  Future<List<String>> names(List<Enclosed> these) async {
    await Future.wait([for (final e in these) e._going]);
    final not = these.where((e) => e.of == null).firstOrNull;
    if (not != null) {
      final name = oneLine(literal(not.name), 60);
      throw Failed(0, '', '$name is not attached. Try it again or remove it, then send.');
    }
    return [for (final e in these) e.of!.id];
  }

  /// They went with a message, and are the host's now.
  void sent(List<Enclosed> these) {
    _all.removeWhere(these.contains);
    _tell();
  }

  @override
  void dispose() {
    _gone = true;
    for (final e in _all) {
      e._wanted = false;
    }
    super.dispose();
  }
}

/// Files among what was dropped, if it is nothing else.
Future<List<String>> filesOf(List<String> paths) async {
  for (final p in paths) {
    if (!File(p).isAbsolute || await FileSystemEntity.type(p) != FileSystemEntityType.file) {
      return const [];
    }
  }
  return paths;
}

/// What goes with the message, over its words.
class EnclosedRow extends StatelessWidget {
  const EnclosedRow(this.all, this.store, {required this.onInline, super.key, this.onEmpty});
  final Enclosures all;
  final HostStore store;

  /// Puts pasted text among the words after all.
  final ValueChanged<String> onInline;

  /// The last was taken away: where the keyboard goes.
  final VoidCallback? onEmpty;

  void _remove(Enclosed e) {
    all.remove(store, e);
    if (all.isEmpty) onEmpty?.call();
  }

  Widget _chip(BuildContext context, Enclosed e) {
    final of = e.of, name = oneLine(literal(e.name), 80);
    final lines = e.text == null ? null : e.lines;
    final dpr = MediaQuery.devicePixelRatioOf(context);
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: (_, k) {
        final takes =
            k.logicalKey == LogicalKeyboardKey.backspace ||
            k.logicalKey == LogicalKeyboardKey.delete;
        if (k is! KeyDownEvent || !takes) return KeyEventResult.ignored;
        _remove(e);
        return KeyEventResult.handled;
      },
      child: AttachedChip(
        name: lines == null ? e.name : 'Pasted text',
        detail:
            e.problem ??
            (of == null
                ? 'Attaching'
                : lines != null
                ? '$lines ${lines == 1 ? 'line' : 'lines'}'
                : kindOf(of)),
        fault: e.problem != null,
        picture: of == null || of.kind != AttachedKind.image || of.width == null
            ? null
            : SizedBox.square(
                dimension: 24,
                child: Center(
                  child: AttachedPicture(
                    Picture.small(of.id, () => store.attached(of.id), 24, dpr),
                    of,
                    high: 24,
                    wide: 24,
                    // As much less round as it stands in.
                    radius: AxRadius.tick,
                  ),
                ),
              ),
        keys: [
          if (e.problem != null && all.all.indexOf(e) < Attached.most)
            AxButton(
              label: 'Again',
              tone: AxTone.quiet,
              size: 24,
              onPressed: () => all.retry(store, e),
            ),
          if (e.text case final text?)
            AxButton(
              label: 'Put in the message',
              tone: AxTone.quiet,
              size: 24,
              onPressed: () {
                onInline(text);
                _remove(e);
              },
            ),
          AxButton.icon(
            AxIcon.close,
            label: 'Remove $name',
            tone: AxTone.quiet,
            size: 24,
            onPressed: () => _remove(e),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: all,
    builder: (context, _) => all.isEmpty
        ? const SizedBox.shrink()
        : Padding(
            padding: const EdgeInsets.fromLTRB(AxSpace.chip, 10, 10, 0),
            // So many that they would push the words away scroll.
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 112),
              child: SingleChildScrollView(
                child: Wrap(
                  spacing: 6,
                  runSpacing: 6,
                  children: [
                    for (final e in all.all)
                      KeyedSubtree(key: ObjectKey(e), child: _chip(context, e)),
                  ],
                ),
              ),
            ),
          ),
  );
}
