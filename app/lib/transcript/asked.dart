import '../host/proto.dart';
import '../host/session_model.dart';
import 'safe_text.dart';
import 'transcript_view.dart';

/// One without words has no place in the transcript.
bool _asks(ItemModel i) => i.kind == ItemKind.prompt && i.source.contains(_word);
final _word = RegExp(r'\S');

/// What an agent was asked, in order: by its person, and by other agents.
List<ItemModel> promptsOf(AgentModel a) => [
  for (final i in a.items)
    if (_asks(i)) i,
];

/// The same, with the row each begins at.
List<(ItemModel, TranscriptRow)> promptsIn(List<TranscriptRow> rows) {
  final out = <(ItemModel, TranscriptRow)>[];
  for (final r in rows) {
    final i = r.item;
    if (i == null || out.isNotEmpty && identical(out.last.$1, i)) continue;
    if (_asks(i)) out.add((i, r));
  }
  return out;
}

/// The first line of what was asked, to know it again by.
String promptLine(ItemModel i) => oneLine(
  literal(
    cutTo(i.source, 2000).split('\n').firstWhere((l) => l.trim().isNotEmpty, orElse: () => ''),
  ),
  120,
);

/// The transcript an agent is shown in, if it is.
final _shown = Expando<TranscriptViewState>('the transcript of an agent');

void showsIn(AgentModel a, TranscriptViewState? v, {TranscriptViewState? was}) {
  if (was == null || identical(_shown[a], was)) _shown[a] = v;
}

/// Goes to one of them where its agent is shown.
void goToPrompt(AgentModel a, ItemModel i) => _shown[a]?.goTo(i);

/// Goes to a part of something that was said, where its agent is shown. False: it is not shown there.
bool goToPart(AgentModel a, ItemModel i, int part) => _shown[a]?.goToPart(i, part) ?? false;
