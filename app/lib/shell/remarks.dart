import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../patterns/models.dart';
import '../patterns/transcript_parts.dart';
import '../transcript/safe_text.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/overlay.dart';
import '../ui/tokens.dart';
import 'drafts.dart';

/// What a person says about some lines of a file, or about all of it. It is written beside them and
/// kept with what is being said to the agent: it goes with the next message, or into its words.
class Remark {
  Remark(this.path, List<DiffLine> of, {this.side = DiffSide.both, this.digest, this.reads = false})
    : lines = _excerpt(of),
      words = TextEditingController(),
      focus = FocusNode(debugLabel: 'remark') {
    more = of.length - lines.length;
    _name(of);
  }

  final String path;
  final DiffSide side;

  /// It is about the file as it is read, and not about what has changed in it.
  final bool reads;

  /// The lines, as they were when it was begun; none: it is about the file. [more] are not here.
  final List<DiffLine> lines;
  int more = 0;

  /// Of which content they are, and by what they are named.
  String? digest;
  String place = '';

  /// They are not there any more, as they were.
  bool changed = false;
  final TextEditingController words;
  final FocusNode focus;

  bool get says => words.text.trim().isNotEmpty;

  /// Of a remark: this many lines, and this much text.
  static const mostLines = 200, mostText = 16 * 1024;
  static List<DiffLine> _excerpt(List<DiffLine> of) {
    final out = <DiffLine>[];
    var n = 0;
    for (final l in of.take(mostLines)) {
      if (out.isNotEmpty && n + l.text.length > mostText) break;
      n += l.text.length + 1;
      out.add(l);
    }
    return List.unmodifiable(out);
  }

  void _name(List<DiffLine> of) => place = of.isEmpty ? '' : rangeWords(of);

  /// Where it is among [all]: the lines it is about, by what is in them. The very place it was at, or
  /// the only one there is; null: it is not there, or nobody can say which it is.
  List<DiffLine>? among(List<DiffLine> all) {
    if (lines.isEmpty) return const [];
    final there = sideOf(all, side);
    List<DiffLine>? one;
    for (var i = 0; i + lines.length <= there.length; i++) {
      var k = 0;
      while (k < lines.length &&
          there[i + k].kind == lines[k].kind &&
          there[i + k].text == lines[k].text) {
        k++;
      }
      if (k < lines.length) continue;
      final here = there.sublist(i, i + lines.length);
      if (here.first.number == lines.first.number) return here;
      if (one != null) return _twice(there, i);
      one = here;
    }
    return one;
  }

  /// There are two or more: only the one that stands where it stood is meant.
  List<DiffLine>? _twice(List<DiffLine> there, int from) {
    for (var i = from; i + lines.length <= there.length; i++) {
      if (there[i].number != lines.first.number) continue;
      for (var k = 0; k < lines.length; k++) {
        if (there[i + k].kind != lines[k].kind || there[i + k].text != lines[k].text) return null;
      }
      return there.sublist(i, i + lines.length);
    }
    return null;
  }

  /// The file was looked at again, and is [digest] now; [all] are its lines.
  void settle(List<DiffLine> all, String? now) {
    if (now != null && now == digest) {
      changed = false;
      return;
    }
    final here = among(all) ?? among(withoutSpace(all));
    changed = here == null;
    if (here == null) return;
    digest = now;
    if (more == 0) _name(here);
  }

  /// As it is said to the agent. What is quoted is indented: nothing in it can end the quotation.
  String get text {
    String sign(DiffLine l) => switch (l.kind) {
      DiffKind.add => '+',
      DiffKind.remove => '-',
      DiffKind.same => ' ',
    };
    return [
      [
        'On $path',
        if (place.isNotEmpty) ', $place',
        if (digest != null) ' (as of $digest${changed ? '; these lines have changed since' : ''})',
        ':',
      ].join(),
      for (final l in lines) '    ${sign(l)} ${l.text}',
      if (more > 0) '    ($more more lines)',
      words.text.trim(),
    ].join('\n');
  }

  void dispose() {
    words.dispose();
    focus.dispose();
  }
}

/// The remarks that are kept with what is being said to one agent.
class Remarks extends ChangeNotifier {
  final _all = <Remark>[];

  /// In the order of files and lines.
  List<Remark> get all => _all;

  /// At most.
  static const most = 50;

  /// Its person wants to see where it is: whoever shows its lines goes there, and takes this away.
  Remark? wanted;
  void review(Remark r) {
    wanted = r;
    notifyListeners();
  }

  /// Those with words.
  List<Remark> get said => [
    for (final r in _all)
      if (r.says) r,
  ];

  /// One about these lines; the one there is, if they have one. Null: there are as many as there may
  /// be. One that was begun and has no words goes.
  Remark? begin(
    String path,
    List<DiffLine> lines, {
    DiffSide side = DiffSide.both,
    String? digest,
    bool reads = false,
  }) {
    final fresh = Remark(path, lines, side: side, digest: digest, reads: reads);
    final same = _all
        .where((r) => r.path == path && r.reads == reads && r.place == fresh.place && !r.changed)
        .firstOrNull;
    for (final r in _all.where((r) => !r.says && r != same).toList()) {
      _drop(r);
    }
    if (same != null || _all.length >= most) {
      fresh.dispose();
      if (same != null) _ask(same);
      notifyListeners();
      return same;
    }
    // Not at each letter: what is shown elsewhere is whether it says something.
    var said = false;
    fresh.words.addListener(() {
      if (fresh.says == said) return;
      said = !said;
      notifyListeners();
    });
    _all.add(fresh);
    int at(Remark r) => r.lines.isEmpty ? 0 : r.lines.first.number;
    _all.sort((a, b) {
      final p = a.path.compareTo(b.path);
      return p != 0 ? p : at(a).compareTo(at(b));
    });
    notifyListeners();
    _ask(fresh);
    return fresh;
  }

  /// It has the keyboard, once it is there.
  static void _ask(Remark r) => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (r.focus.context != null) r.focus.requestFocus();
  });

  void _drop(Remark r) {
    if (!_all.remove(r)) return;
    if (wanted == r) wanted = null;
    // It is on the screen for this frame still.
    WidgetsBinding.instance.addPostFrameCallback((_) => r.dispose());
  }

  void remove(Remark r) {
    _drop(r);
    notifyListeners();
  }

  void removeAll(Iterable<Remark> rs) {
    rs.toList().forEach(_drop);
    notifyListeners();
  }

  /// Files were looked at again: each remark is where its lines are now.
  void settle((List<DiffLine>, String?)? Function(String path) file) {
    var any = false;
    for (final r in _all.where((r) => !r.reads)) {
      final (was, before, place) = (r.changed, r.digest, r.place);
      final f = file(r.path);
      f == null ? r.changed = r.lines.isNotEmpty : r.settle(f.$1, f.$2);
      any |= was != r.changed || before != r.digest || place != r.place;
    }
    if (any) notifyListeners();
  }

  /// The same for a file that is read, whose [lines] are [digest].
  void settleRead(String path, List<String> lines, String? digest) {
    final of = _all.where((r) => r.reads && r.path == path && r.digest != digest).toList();
    if (of.isEmpty) return;
    final all = asLines(lines, 0, lines.length);
    for (final r in of) {
      r.settle(all, digest);
    }
    notifyListeners();
  }

  /// Lines of a file that is read, as those of a change that stayed: from [from] to before [to].
  static List<DiffLine> asLines(List<String> lines, int from, int to) => [
    for (var i = from; i < to; i++) DiffLine(DiffKind.same, i + 1, cutTo(lines[i], 1000)),
  ];

  @override
  void dispose() {
    for (final r in _all) {
      r.dispose();
    }
    super.dispose();
  }
}

/// Where a remark is written, under the lines it is about.
class RemarkEditor extends StatelessWidget {
  const RemarkEditor(this.remark, this.draft, {required this.agent, super.key, this.onAdded});
  final Remark remark;
  final Draft draft;

  /// Who hears it.
  final String agent;

  /// It went into the message.
  final VoidCallback? onAdded;

  void _add() {
    // While an input method is composing, Enter is its own.
    final composing = remark.words.value.composing;
    if (composing.isValid && !composing.isCollapsed || !remark.says) return;
    draft.add(remark.text);
    draft.remarks.remove(remark);
    onAdded?.call();
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, r = remark;
    return Padding(
      padding: const EdgeInsets.fromLTRB(12, 6, 12, 8),
      child: ListenableBuilder(
        listenable: r.words,
        builder: (context, _) => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            CallbackShortcuts(
              bindings: {
                const SingleActivator(LogicalKeyboardKey.enter): _add,
                // What was written stays: it is taken away by its key.
                const SingleActivator(LogicalKeyboardKey.escape): () =>
                    r.says ? r.focus.unfocus() : draft.remarks.remove(r),
              },
              child: AxField(
                label: 'About ${r.place.isEmpty ? 'the file' : r.place}',
                controller: r.words,
                focusNode: r.focus,
                placeholder: 'Comment for $agent',
              ),
            ),
            const SizedBox(height: 6),
            Wrap(
              spacing: 6,
              runSpacing: 6,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                AxButton(
                  label: 'Add to message',
                  // Nothing written yet: that is where it is written.
                  onPressed: () => r.says ? _add() : r.focus.requestFocus(),
                ),
                AxButton(
                  label: r.says ? 'Remove' : 'Cancel',
                  onPressed: () => draft.remarks.remove(r),
                ),
                Text(
                  r.changed
                      ? 'These lines have changed since. It is sent with them as they were.'
                      : r.says
                      ? 'Goes with your next message.'
                      : r.place.isEmpty
                      ? 'About the whole file.'
                      : 'About ${r.place}.',
                  style: t.type.small.ink(r.changed ? c.attentionText : c.ink3),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

/// How many comments go with the message that is being written, and what they are.
class RemarksKey extends StatelessWidget {
  const RemarksKey(this.remarks, {super.key, this.onReview});
  final Remarks remarks;

  /// Shows where one is.
  final ValueChanged<Remark>? onReview;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: remarks,
    builder: (context, _) {
      final all = remarks.said;
      if (all.isEmpty) return const SizedBox.shrink();
      final n = all.length == 1 ? '1 comment' : '${all.length} comments';
      return Padding(
        padding: const EdgeInsets.fromLTRB(AxSpace.chip, 8, 10, 0),
        child: Align(
          alignment: Alignment.centerLeft,
          child: AxPopover(
            width: 380,
            anchor: (context, open, toggle) => AxChip(
              label: '$n on files go with the message',
              words: '$n with this message',
              icon: AxIcon.comment,
              open: open,
              onPressed: toggle,
            ),
            panel: (context, close) => ListenableBuilder(
              listenable: remarks,
              builder: (context, _) => Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  for (final r in remarks.said) _Row(r, remarks, close, onReview),
                  if (remarks.said.length > 1)
                    Align(
                      alignment: Alignment.centerRight,
                      child: Padding(
                        padding: const EdgeInsets.fromLTRB(0, 6, 4, 2),
                        child: AxButton(
                          label: 'Remove all',
                          onPressed: () {
                            close();
                            remarks.removeAll(remarks.said);
                          },
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      );
    },
  );
}

class _Row extends StatelessWidget {
  const _Row(this.remark, this.remarks, this.close, this.onReview);
  final Remark remark;
  final Remarks remarks;
  final VoidCallback close;
  final ValueChanged<Remark>? onReview;

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, r = remark;
    final name = oneLine(literal(r.path), 200);
    final where = [name.split('/').last, if (r.place.isNotEmpty) r.place].join(', ');
    return Padding(
      padding: const EdgeInsets.fromLTRB(AxSpace.row, 6, 2, 6),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text(
                  r.changed ? '$where (changed since)' : where,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: t.type.small.ink(r.changed ? c.attentionText : c.ink3),
                ),
                const SizedBox(height: 2),
                Text(
                  visible(cutTo(r.words.text.trim(), 400)),
                  maxLines: 3,
                  overflow: TextOverflow.ellipsis,
                  style: t.type.ui.ink(c.ink1),
                ),
              ],
            ),
          ),
          const SizedBox(width: 8),
          if (onReview case final go?)
            AxButton(
              label: 'Review',
              tone: AxTone.quiet,
              size: 26,
              onPressed: () {
                close();
                go(r);
              },
            ),
          AxButton.icon(
            AxIcon.close,
            label: 'Remove the comment on $where',
            tone: AxTone.quiet,
            size: 26,
            onPressed: () {
              if (remarks.said.length == 1) close();
              remarks.remove(r);
            },
          ),
        ],
      ),
    );
  }
}

/// Scrolls until [there] is built and in sight, beginning at [from], which is not past it. How long a
/// list is that has not been built is not known, so it goes on by what can be seen.
Future<BuildContext?> reach(ScrollController s, double from, BuildContext? Function() there) async {
  if (there() == null && s.hasClients) {
    s.jumpTo(from.clamp(0, s.position.maxScrollExtent));
    await WidgetsBinding.instance.endOfFrame;
  }
  for (var i = 0; i < 400 && s.hasClients && there() == null; i++) {
    final p = s.position;
    if (p.pixels >= p.maxScrollExtent) break;
    s.jumpTo((p.pixels + p.viewportDimension * .9).clamp(0, p.maxScrollExtent));
    await WidgetsBinding.instance.endOfFrame;
  }
  final at = there();
  if (at == null || !at.mounted) return null;
  await Scrollable.ensureVisible(at, alignment: .3);
  return at.mounted ? at : null;
}
