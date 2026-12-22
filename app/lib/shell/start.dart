import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../host/host_store.dart';
import '../host/link.dart';
import '../host/proto.dart';
import '../transcript/safe_text.dart';
import '../ui/commands.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/marks.dart';
import '../ui/overlay.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import 'attach.dart';
import 'drafts.dart';
import 'handed.dart';
import 'offers.dart';
import 'models_part.dart';
import 'plans.dart';
import 'programs.dart';

/// What the host said, in a sentence.
String wordsOf(Object e) => switch (e) {
  Failed(:final message) => message,
  LinkClosed(:final why) => why,
  _ => '$e',
};

ServiceMark? markOf(String? provider, String? model, [String? harness]) =>
    ServiceMark.of(model) ??
    switch (harness) {
      'claude' => ServiceMark.claudecode,
      'codex' => ServiceMark.codex,
      'agy' => ServiceMark.antigravity,
      'agent' => ServiceMark.cursor,
      final h? when h != 'axiom' => ServiceMark.of(h),
      _ => null,
    } ??
    switch (provider) {
      'anthropic' => ServiceMark.claude,
      'claude-code' => ServiceMark.claudecode,
      'openai' || 'chatgpt' => ServiceMark.openai,
      'gemini' => ServiceMark.gemini,
      'openrouter' => ServiceMark.openrouter,
      'bedrock' => ServiceMark.bedrock,
      _ => null,
    };

const accessItems = [
  AxMenuItem(Access.read, 'Read only', detail: 'changes nothing'),
  AxMenuItem(Access.ask, 'Ask first', detail: 'before each change and command'),
  AxMenuItem(Access.work, 'Work without asking', detail: 'contained in the folder'),
];

/// How much an agent may do. It is said where one writes to it.
class AccessKey extends StatelessWidget {
  const AccessKey(
    this.access, {
    required this.can,
    required this.of,
    required this.onChanged,
    super.key,
  });
  final Access access;

  /// What there is a mode for, and of which harness.
  final List<Access> can;
  final String of;
  final ValueChanged<Access> onChanged;

  @override
  Widget build(BuildContext context) => AxSelect<Access>(
    label: 'Access',
    quiet: true,
    command: Command.access,
    icon: AxIcon.shield,
    items: [
      for (final i in accessItems)
        if (can.contains(i.value))
          i
        else
          AxMenuItem(i.value, i.label, enabled: false, why: '$of has no mode for it'),
    ],
    value: access,
    onChanged: onChanged,
  );
}

/// One labelled part of a form. Labels stand over what they name, on the surface itself.
class FormPart extends StatelessWidget {
  const FormPart(this.label, {required this.child, super.key, this.note});

  /// Null for what names itself, as a select does.
  final String? label;
  final String? note;
  final Widget child;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return Padding(
      padding: const EdgeInsets.only(bottom: 16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (label case final l?) ...[
            ExcludeSemantics(child: Text(l, style: t.type.label.ink(c.ink2))),
            const SizedBox(height: 6),
          ],
          child,
          if (note case final n?) ...[
            const SizedBox(height: 6),
            Text(n, style: t.type.label.ink(c.ink3)),
          ],
        ],
      ),
    );
  }
}

/// A page beside the work: what is set up there, in one column.
class PageFrame extends StatelessWidget {
  const PageFrame(this.children, {super.key, this.problem});
  final List<Widget> children;
  final String? problem;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return SingleChildScrollView(
      padding: const EdgeInsets.fromLTRB(24, 34, 24, 32),
      child: Align(
        alignment: Alignment.topCenter,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 640),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              ...children,
              if (problem case final p?)
                Semantics(
                  liveRegion: true,
                  child: Padding(
                    padding: const EdgeInsets.only(top: 12),
                    child: Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Padding(
                          padding: const EdgeInsets.only(top: 2),
                          child: AxGlyph(AxIcon.warn, color: c.faultText),
                        ),
                        const SizedBox(width: 8),
                        Expanded(child: Text(visible(p), style: t.type.ui.ink(c.faultText))),
                      ],
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Lines of one kind on one raised surface, a groove between them.
class Card extends StatelessWidget {
  const Card(this.lines, {super.key});
  final List<Widget> lines;
  @override
  Widget build(BuildContext context) {
    final c = Ax.of(context).colors;
    return Surface(
      c.plate,
      radius: AxRadius.card,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final (i, l) in lines.indexed) ...[
            if (i > 0) const Hairline(),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: AxSpace.card, vertical: 11),
              child: l,
            ),
          ],
        ],
      ),
    );
  }
}

/// Something that can be chosen or not, and what that means.
class OptionLine extends StatelessWidget {
  const OptionLine({
    required this.label,
    required this.value,
    required this.onChanged,
    super.key,
    this.note,
    this.trailing,
    this.below,
  });
  final String label;
  final String? note;
  final bool value;
  final ValueChanged<bool> onChanged;
  final Widget? trailing, below;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  AxCheck(label: label, value: value, onChanged: onChanged),
                  if (note case final n?)
                    Padding(
                      padding: const EdgeInsets.only(left: 25, top: 1),
                      child: Text(n, style: t.type.label.ink(c.ink3)),
                    ),
                ],
              ),
            ),
            ?trailing,
          ],
        ),
        ?below,
      ],
    );
  }
}

/// `~` as a shell has it. Everything else is the host's to judge.
String wholePath(String p) {
  final home = Platform.environment[Platform.isWindows ? 'USERPROFILE' : 'HOME'];
  if (home == null || !(p == '~' || p.startsWith('~/') || p.startsWith(r'~\'))) return p;
  return home + p.substring(1);
}

/// Folders that sessions are about, the last used first.
List<String> recentFolders(List<SessionInfo> sessions, {int most = 8}) {
  final out = <String>{};
  for (final s in sessions) {
    if (s.workspace case final w? when w.isNotEmpty) out.add(w);
    if (out.length >= most) break;
  }
  return out.toList();
}

/// What a person is setting up, and how far it has come. It outlives the page: adding an account on
/// the way, or looking at another session, loses nothing.
class StartDraft extends ChangeNotifier {
  StartDraft(this.store, {this.into}) {
    for (final c in [say, folder, model, name]) {
      c.addListener(notifyListeners);
    }
    enclosed.addListener(tell);
    folder.addListener(_folderNamed);
    model.addListener(_modelNamed);
  }
  final HostStore store;

  /// The session it is to be another agent of; null: a session of its own.
  final String? into;

  /// What its page is over, and says of what it does.
  String get heading => into != null ? 'Add an agent' : 'What should we work on?';
  String get act => into != null ? 'Add agent' : 'Start session';
  AxIcon get sign => AxIcon.up;
  String get asks =>
      into != null ? 'What it should do. You can also say it later' : 'Describe a task';

  /// It has a name of its own, written over the words, such as this one.
  String? get names => into != null ? 'Name, such as Reviewer' : null;

  /// What it needs besides before it can begin, in a sentence without its end.
  String? get wants => null;

  /// How that sentence ends, and what it does then.
  String get to => 'to begin';
  String get doing => 'Starting';

  /// It is held to reading, and that is no choice.
  bool get onlyReads => false;

  /// What it is told first.
  String get told => say.text.trim();

  /// What is set over the words besides a name.
  Widget? over(BuildContext context) => null;
  final say = TextEditingController(), folder = TextEditingController();
  final model = TextEditingController(), name = TextEditingController();

  /// What came for the box from outside.
  late final handed = Handed(say, folder, asItWas: _asItWas)..addListener(tell);

  /// What it runs with: unless its person chooses, an account's model in whichever runs them.
  String harness = chosenRunner;

  /// A model of an account, not a program's own.
  bool get ofAccounts => runsAccounts(store, harness);

  /// The folder's own settings for that may take effect: said for one folder and what runs it, and
  /// for no other.
  bool get trust => _trust != null && _trust == _now;
  set trust(bool yes) => _trust = yes ? _now : null;
  (String, String?)? _trust;
  (String, String?) get _now => (folder.text.trim(), delegated?.id);

  /// Whether what runs it cannot be told to ignore the folder's own settings, as it is set up now.
  bool get needsTrust {
    final h = delegated;
    return h != null && (ofAccounts ? h.accountsNeedTrust : h.needsTrust);
  }

  /// What it may be, as it is set up now.
  List<Access> get can => delegated?.access ?? Access.values;

  void fit() {
    // Asking first if it can, otherwise working: one that only looks is chosen, never fallen into
    // (the owner, 2026-11-29).
    if (!can.contains(access)) {
      access = [Access.ask, Access.work, Access.read].where(can.contains).firstOrNull ?? access;
    }
  }

  /// How hard it is to try, and how fast; empty: as is usual.
  String effort = '', speed = '';

  /// The account that is used now.
  String? get on => ofAccounts ? connection ?? store.own.firstOrNull?.id : account;

  /// What is known of the model that is chosen.
  ModelInfo? get info => infoOf(store, harness, on, model.text.trim());

  /// How hard what is chosen can be told to try. A program may take it of a model it has not told of.
  List<String> get efforts =>
      info?.efforts ?? ((delegated?.effort ?? false) ? const ['low', 'medium', 'high'] : const []);

  /// What cannot be said to what is chosen now is not said.
  void fitModel() {
    if (!efforts.contains(effort)) effort = '';
    if (!(info?.speeds.contains(speed) ?? false)) speed = '';
  }

  /// A person has chosen what it runs with in this draft: no folder's settings change it any more.
  bool _picked = false;

  /// Chooses one of those that are offered.
  void choose(Offer o) => change(() {
    _picked = true;
    if (o.harness != harness) {
      harness = o.harness;
      trust = false;
      problem = null;
    }
    if (o.provider != null) {
      connection = o.connection;
    } else {
      account = o.connection;
    }
    model.text = o.model.id;
    fit();
    fitModel();
  });

  /// In a copy of the folder of its own. Beside others it is, if nobody says otherwise.
  late bool apart = into != null;
  bool get worksApart => apart && access != Access.read;

  /// Of a program: another account than its first.
  String? account;

  /// Who runs it: of an account's model nobody chose a harness for, the one chosen in Settings.
  HarnessInfo? get delegated => harness == chosenRunner
      ? runnerOf(store, harness)
      : store.harnesses.where((h) => h.id == harness).firstOrNull;

  void runWith(String id) => change(() {
    _picked = true;
    harness = id;
    problem = null;
    trust = false;
    account = null;
    model.clear();
    fit();
    fitModel();
  });
  String? connection, problem;
  Access access = Access.ask;
  bool busy = false;

  String? _looked, _asked;
  bool _gone = false;

  /// Made already, if a later step failed: used, not made again.
  _Made? _made;
  final _prompt = Draft();

  /// Files that go with the first words.
  Enclosures get enclosed => _prompt.enclosed;

  /// Whether they can.
  bool get attaches => true;

  /// The agent that was made last.
  String? last;

  void change(VoidCallback f) {
    f();
    tell();
  }

  /// What was being written when the window closed last, and for which folder.
  void restore(String words, String where) {
    say.text = words;
    _where = where;
  }

  String _where = '';

  /// What it runs with and what it may do, to be had again: another folder can bring its own.
  VoidCallback _asItWas() {
    final (h, c, a, m) = (harness, connection, account, model.text);
    final (e, s, may, picked) = (effort, speed, access, _picked);
    return () => change(() {
      harness = h;
      connection = c;
      account = a;
      model.text = m;
      effort = e;
      speed = s;
      access = may;
      _picked = picked;
    });
  }

  bool _recalled = false;

  /// Begins as its person last worked: where, and with what. Once, and never over what they have set.
  /// How much it may do is not taken over: that is said each time.
  void recall() {
    final m = store.current;
    if (_recalled || m == null && store.sessions.isEmpty) return;
    _recalled = true;
    if (into == null && folder.text.isEmpty) {
      folder.text = _where.isNotEmpty
          ? _where
          : m?.workspace ?? recentFolders(store.sessions, most: 1).firstOrNull ?? '';
    }
    final x = m?.agents.values.where((a) => a.access != null).firstOrNull?.execution;
    if (x == null || harness != chosenRunner || connection != null || model.text.isNotEmpty) {
      return;
    }
    // An account's model in whichever runs them now.
    if (runsAccounts(store, x.harness)) {
      if (!store.own.any((c) => c.id == x.connection)) return;
      connection = x.connection;
    } else {
      if (!store.harnesses.any((h) => h.id == x.harness && h.program != null)) return;
      harness = x.harness;
      if (store.accountsOf(harness).any((c) => c.id == x.connection)) account = x.connection;
    }
    model.text = x.model ?? '';
    effort = x.effort ?? '';
    fit();
  }

  void tell() {
    if (!_gone) notifyListeners();
  }

  /// As something was set up before.
  void take(
    Execution x, {
    required String at,
    required Access access,
    required bool trust,
    required bool apart,
  }) {
    _recalled = _picked = true;
    folder.text = at;
    if (runsAccounts(store, x.harness)) {
      harness = runnerOf(store, x.harness)?.chosen ?? true ? chosenRunner : x.harness;
      connection = x.connection;
    } else {
      harness = x.harness;
      account = x.connection;
    }
    model.text = x.model ?? '';
    effort = x.effort ?? '';
    speed = x.speed ?? '';
    this
      ..access = access
      ..apart = apart
      ..trust = trust;
  }

  /// What it runs on, as it is set up now; [c] is the account of an account's model.
  Execution execution(Connection? c) {
    final other = !ofAccounts, written = model.text.trim();
    return Execution(
      harness: harness,
      provider: other ? null : c!.provider,
      model: written.isEmpty ? null : written,
      connection: other ? account : c!.id,
      effort: efforts.contains(effort) ? effort : null,
      speed: (info?.speeds.contains(speed) ?? false) ? speed : null,
    );
  }

  /// Whether the folder's own settings may take effect, where that is a question.
  bool get trusted => (needsTrust || !ofAccounts) && trust;

  Timer? _named;

  /// What can be said to a model that is in no list is asked for a moment after it has been named.
  void _modelNamed() {
    _named?.cancel();
    final c = on, m = model.text.trim();
    if (!ofAccounts || c == null || m.isEmpty || info != null) return;
    _named = Timer(const Duration(milliseconds: 400), () {
      unawaited(store.about(c, m).catchError((Object _) {}));
    });
  }

  /// Begins as sessions in a folder begin once it has been named.
  void _folderNamed() {
    final path = wholePath(folder.text.trim());
    if (path == _looked) return;
    _looked = path;
    if (path.isEmpty) return;
    if (store.folderAt(path) case final f? when !_picked) change(() => _begin(f));
  }

  /// Begins as its person said sessions in this folder begin, as far as that can be had now.
  void _begin(FolderInfo f) {
    if (f.access case final a? when a != Access.unknown) access = a;
    final x = f.execution;
    if (x == null) {
      fit();
      return;
    }
    if (runsAccounts(store, x.harness)) {
      if (!store.own.any((c) => c.id == x.connection)) return fit();
      harness = chosenRunner;
      connection = x.connection;
    } else {
      if (!store.harnesses.any((h) => h.id == x.harness && h.program != null)) return fit();
      harness = x.harness;
      account = store.accountsOf(harness).any((c) => c.id == x.connection) ? x.connection : null;
    }
    model.text = x.model ?? '';
    effort = x.effort ?? '';
    fit();
    fitModel();
  }

  /// Asks for the models of the chosen connection, once.
  void ask(String? id) {
    if (id == null || id == _asked) return;
    _asked = id;
    unawaited(
      store
          .models(id)
          .then(
            (_) {},
            onError: (Object e) {
              if (_asked != id) return;
              // Asked again when it is chosen again.
              _asked = null;
              change(() => problem = wordsOf(e));
            },
          ),
    );
  }

  /// Where it works, if it does now. [shown]: whether its person still waits for it.
  Future<String?> start(Connection? c, bool Function() shown) async {
    change(() {
      busy = true;
      problem = null;
    });
    try {
      final files = enclosed.all, names = await enclosed.names(files);
      final text = told, where = wholePath(folder.text.trim());
      // As it was when Start was pressed.
      final trusted = this.trusted, x = execution(c);
      final as = [harness, '$trusted', '$worksApart'].join('\n');
      var m = _made;
      if (m == null || m.folder != where || (m.agent != null && m.follows != as)) {
        final session =
            into ??
            await store.create(
              oneLine(text.isEmpty && files.isNotEmpty ? files.first.name : text, 80),
              workspace: where,
            );
        m = _Made(session, where);
        _made = m;
      }
      final how = (x.provider, x.model, x.connection, x.effort, x.environment, x.speed, access);
      if (m.agent == null) {
        m.agent = await store.addAgent(
          m.session,
          into == null ? 'Lead' : name.text.trim(),
          x,
          access,
          trust: trusted,
          apart: worksApart,
        );
        m
          ..how = how
          ..follows = as;
      } else if (m.how != how) {
        await store.setAgent(m.session, m.agent!, execution: x, access: access);
        m.how = how;
      }
      if (shown() && into == null) await store.open(m.session);
      if (text.isNotEmpty || names.isNotEmpty) {
        final key = _prompt.keyFor('${m.session} $text', with_: names);
        await (names.isEmpty
            ? store.prompt(m.session, m.agent!, text, key: key)
            : store.promptWith(m.session, m.agent!, text, names, key: key));
      }
      last = m.agent;
      _made = null;
      _prompt.heard();
      enclosed.sent(files);
      say.clear();
      name.clear();
      return m.session;
    } on Object catch (e) {
      problem = wordsOf(e);
      return null;
    } finally {
      busy = false;
      tell();
    }
  }

  @override
  void dispose() {
    _gone = true;
    _named?.cancel();
    handed.dispose();
    say.dispose();
    folder.dispose();
    model.dispose();
    name.dispose();
    _prompt.dispose();
    super.dispose();
  }
}

class _Made {
  _Made(this.session, this.folder);
  final String session, folder;
  String? agent, follows;
  Object? how;
}

String providerName(String p) => switch (p) {
  'anthropic' => 'Anthropic API',
  'openai' => 'OpenAI API',
  'chatgpt' => 'ChatGPT plan',
  'gemini' => 'Gemini API',
  'openrouter' => 'OpenRouter',
  'bedrock' => 'Amazon Bedrock',
  'claude-code' => 'Claude Code, another account',
  'lm-studio' => 'LM Studio on this machine',
  'openai-compatible' => 'OpenAI-compatible server',
  _ => oneLine(p, 40),
};

/// Where a key for a provider comes from, if it answers no one without.
String? _keyFrom(String p) => switch (p) {
  'anthropic' => 'the Anthropic console',
  'openai' => 'the OpenAI platform',
  'gemini' => 'Google AI Studio',
  'openrouter' => 'OpenRouter',
  'bedrock' => 'the Amazon Bedrock console',
  _ => null,
};

/// Where Bedrock's models are, for a region. What is no region makes no such address, and the host
/// refuses it.
String bedrockAt(String region) => 'https://bedrock-runtime.$region.amazonaws.com';

/// Accounts, keys and servers. Several for one provider is normal (PR-4).
class AccountsPage extends StatefulWidget {
  const AccountsPage(this.store, {required this.onDone, super.key});
  final HostStore store;
  final VoidCallback onDone;
  @override
  State<AccountsPage> createState() => _AccountsPageState();
}

class _AccountsPageState extends State<AccountsPage> {
  final _name = TextEditingController(), _url = TextEditingController();
  final _key = TextEditingController(), _region = TextEditingController();
  String _provider = 'lm-studio';
  String? _problem, _leaving;
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    for (final c in [_name, _url, _key, _region]) {
      c.addListener(() => setState(() {}));
    }
  }

  @override
  void dispose() {
    _name.dispose();
    _url.dispose();
    _key.dispose();
    _region.dispose();
    super.dispose();
  }

  Future<void> _do(Future<void> Function() f) async {
    setState(() {
      _busy = true;
      _problem = null;
    });
    try {
      await f();
    } on Object catch (e) {
      if (mounted) setState(() => _problem = wordsOf(e));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _add() => _do(() async {
    final secret = _key.text.trim();
    await widget.store.connect(
      _name.text.trim(),
      _provider,
      url: switch (_provider) {
        'openai-compatible' => _url.text.trim(),
        'bedrock' => bedrockAt(_region.text.trim()),
        _ => null,
      },
      secret: secret.isEmpty ? null : secret,
    );
    _key.clear();
    _name.clear();
    _url.clear();
    _region.clear();
  });

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.store,
    builder: (context, _) {
      final t = Ax.of(context), c = t.colors;
      final own = _provider == 'openai-compatible';
      final region = _provider == 'bedrock';
      final from = _keyFrom(_provider);
      final programs = [
        for (final h in widget.store.harnesses)
          if (h.program != null && h.accounts != null) h.accounts!,
      ];
      final program = programs.contains(_provider);
      final ready =
          !_busy &&
          _name.text.trim().isNotEmpty &&
          (!own || _url.text.trim().isNotEmpty) &&
          (!region || _region.text.trim().isNotEmpty) &&
          (from == null || _key.text.trim().isNotEmpty);
      return PageFrame(problem: _problem, [
        PlansPart(widget.store),
        if (widget.store.connections.isNotEmpty) ...[
          Card([
            for (final x in widget.store.connections)
              Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Row(
                    children: [
                      if (markOf(x.provider, null) case final m?)
                        AxServiceMark(m, size: 16)
                      else
                        AxGlyph(AxIcon.web, color: c.ink3),
                      const SizedBox(width: 12),
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              oneLine(x.name, 80),
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: t.type.uiMedium,
                            ),
                            Text(
                              [
                                providerName(x.provider),
                                if (x.url case final u?) oneLine(u, 60),
                                switch (x) {
                                  Connection(signIn: _?) => 'its own sign-in',
                                  Connection(plan: true) => 'signed in before',
                                  Connection(lasts: true) => 'key in the system\'s store',
                                  Connection(secret: true) => 'key until the host stops',
                                  _ => 'no key',
                                },
                              ].join(' · '),
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: t.type.small.ink(c.ink3),
                            ),
                          ],
                        ),
                      ),
                      const SizedBox(width: 10),
                      if (_leaving == x.id) ...[
                        AxButton(
                          label: 'Keep',
                          autofocus: true,
                          onPressed: () => setState(() => _leaving = null),
                        ),
                        const SizedBox(width: 8),
                        AxButton(
                          label: 'Remove ${oneLine(x.name, 30)}',
                          onPressed: _busy
                              ? null
                              : () => unawaited(
                                  _do(() async {
                                    await widget.store.disconnect(x.id);
                                    _leaving = null;
                                  }),
                                ),
                        ),
                      ] else
                        AxButton(
                          label: 'Remove',
                          onPressed: _busy ? null : () => setState(() => _leaving = x.id),
                        ),
                    ],
                  ),
                  if (x.problem case final p?)
                    Padding(
                      padding: const EdgeInsets.only(left: 28, top: 8),
                      child: Text(visible(p), style: t.type.small.ink(c.faultText)),
                    ),
                  if (x.signIn case final command?)
                    Padding(
                      padding: const EdgeInsets.only(left: 28, top: 8),
                      child: _SignIn(command, leaving: _leaving == x.id),
                    ),
                ],
              ),
          ]),
          const SizedBox(height: 24),
        ],
        Semantics(header: true, child: Text('Add an account', style: t.type.title)),
        const SizedBox(height: 12),
        FormPart(
          null,
          child: Align(
            alignment: Alignment.centerLeft,
            child: AxSelect<String>(
              label: 'Add',
              named: false,
              items: [
                for (final p in const [
                  'lm-studio',
                  'anthropic',
                  'openai',
                  'gemini',
                  'openrouter',
                  'bedrock',
                  'openai-compatible',
                ].followedBy(programs))
                  AxMenuItem(p, providerName(p), mark: markOf(p, null)),
              ],
              value: _provider,
              onChanged: (v) => setState(() {
                _provider = v;
                _problem = null;
                _key.clear();
              }),
            ),
          ),
        ),
        FormPart(
          'Name',
          child: AxField(label: 'Name', controller: _name, placeholder: 'To tell it apart'),
        ),
        if (own)
          FormPart(
            'Address',
            note: 'Up to and including /v1. Without https only on this machine.',
            child: AxField(
              label: 'Address',
              controller: _url,
              mono: true,
              placeholder: 'https://example.com/v1',
            ),
          ),
        if (region)
          FormPart(
            'Region',
            note: 'The AWS region the key is for. The key goes to Bedrock there and nowhere else.',
            child: AxField(
              label: 'Region',
              controller: _region,
              mono: true,
              placeholder: 'us-east-1',
            ),
          ),
        if (program)
          Padding(
            padding: const EdgeInsets.only(bottom: 16),
            child: Text(
              'Claude Code keeps this account in its own folder. You sign in yourself, in a terminal, '
              'with the command shown once it is added. Agents use it only where you choose it.',
              style: t.type.label.ink(c.ink3),
            ),
          ),
        if (_provider != 'lm-studio' && !program)
          FormPart(
            'Key',
            note: from != null
                ? 'An API key from $from. It goes to the system\'s store.'
                : 'If the server needs one. It goes to the system\'s store.',
            child: AxField(label: 'Key', controller: _key, secret: true, mono: true),
          ),
        Row(
          mainAxisAlignment: MainAxisAlignment.end,
          children: [
            AxButton(label: 'Done', onPressed: widget.onDone),
            const SizedBox(width: 8),
            AxButton(
              label: 'Add',
              tone: AxTone.primary,
              onPressed: ready ? () => unawaited(_add()) : null,
            ),
          ],
        ),
        const SizedBox(height: 28),
        ProgramsPart(widget.store),
        const SizedBox(height: 28),
        ModelsPart(widget.store),
      ]);
    },
  );
}

/// How an account of a program is signed in to: by its person, in their own terminal.
class _SignIn extends StatefulWidget {
  const _SignIn(this.command, {required this.leaving});
  final String command;

  /// It is about to be removed here.
  final bool leaving;
  @override
  State<_SignIn> createState() => _SignInState();
}

class _SignInState extends State<_SignIn> {
  bool _copied = false;

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Expanded(
              child: Surface(
                c.block,
                radius: AxRadius.key,
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
                  child: Text(
                    // Whole: it is what its person is about to run.
                    literal(widget.command),
                    style: t.type.codeSmall.ink(c.ink2),
                  ),
                ),
              ),
            ),
            const SizedBox(width: 8),
            AxButton(
              label: _copied ? 'Copied' : 'Copy',
              onPressed: () async {
                await Clipboard.setData(ClipboardData(text: widget.command));
                if (mounted) setState(() => _copied = true);
              },
            ),
          ],
        ),
        if (widget.leaving)
          Padding(
            padding: const EdgeInsets.only(top: 4),
            child: Text(
              'Removing it here does not sign it out, and leaves its folder.',
              style: t.type.small.ink(c.ink3),
            ),
          ),
      ],
    );
  }
}
