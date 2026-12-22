import 'dart:async';

import 'package:flutter/widgets.dart';

import '../host/host_store.dart';
import '../host/proto.dart';
import '../host/session_model.dart';
import '../patterns/ask_card.dart';
import '../patterns/completion.dart';
import '../patterns/composer.dart';
import '../patterns/context_gauge.dart';
import '../patterns/execution.dart';
import '../patterns/models.dart';
import '../patterns/transcript_parts.dart';
import '../transcript/safe_text.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/overlay.dart';
import '../ui/prefs.dart';
import '../ui/status.dart';
import '../ui/tokens.dart';
import 'attach.dart';
import 'bring.dart';
import 'drafts.dart';
import 'remarks.dart';
import 'model_picker.dart';
import 'offers.dart';
import 'outside.dart';
import 'plans.dart';
import 'start.dart';
import 'waiting.dart';

/// What an @ is completed to: the other agents of the session, by name, and files of the folder it
/// works in. A name says nothing to anybody by itself, and no file is read for it: both are words.
class _Named extends Completing {
  const _Named(this.store, this.session, this.agent, this.changed);
  final HostStore store;
  final SessionModel session;
  final AgentModel agent;
  final List<String> Function()? changed;

  static const _agents = 5;

  /// Those whose names begin so come first.
  Iterable<AgentModel> _others(String words) {
    final all = [
      for (final a in session.agents.values)
        if (a.id != agent.id && literal(a.name) == a.name && hitsIn(a.name, words) != null) a,
    ];
    bool begins(AgentModel a) => a.name.toLowerCase().startsWith(words.toLowerCase());
    return [...all.where(begins), ...all.where((a) => !begins(a))].take(_agents);
  }

  @override
  List<Choice> now(String words) => [
    for (final a in _others(words))
      Choice(a.name, a.name, icon: AxIcon.chat, detail: 'agent', words: words),
    if (words.isEmpty)
      for (final p in changed?.call().take(_agents) ?? const <String>[])
        ?Choice.file(p, '', more: 'changed'),
  ];

  @override
  Future<List<Choice>> later(String words) async => session.workspace == null
      ? const []
      : [
          for (final p in await store.findFiles(
            session.id,
            words,
            agent: agent.apart ? agent.id : null,
          ))
            ?Choice.file(p, words),
        ];
}

/// What an agent asks, and where it is spoken to. Only for an agent that can act: a replayed one is
/// only shown.
class Talk extends StatefulWidget {
  const Talk(
    this.store,
    this.session,
    this.agent, {
    required this.draft,
    required this.live,
    this.room = double.infinity,
    this.onAgent,
    this.onStop,
    this.drafts,
    this.changed,
    this.onReview,
    super.key,
  });

  /// Files of the folder this agent works in that have been changed: what an @ offers first.
  final List<String> Function()? changed;

  /// Shows the lines something was said about.
  final ValueChanged<Remark>? onReview;

  /// Where what could not be said to a new agent is kept.
  final Drafts? drafts;

  /// Ends the run that is on.
  final VoidCallback? onStop;

  /// Shows another agent of the session.
  final ValueChanged<String>? onAgent;

  /// How high the words of a question may be.
  final double room;
  final HostStore store;
  final SessionModel session;
  final AgentModel agent;
  final Draft draft;

  /// The host answers.
  final bool live;
  @override
  State<Talk> createState() => _TalkState();
}

class _TalkState extends State<Talk> {
  /// Answered from here, until the host says it is closed: not answered twice.
  final _answered = <String>{};

  /// What goes wrong is said where this agent is spoken to, also if somebody has looked elsewhere
  /// meanwhile.
  Future<bool> _do(Future<void> Function() f, {VoidCallback? failed}) async {
    final problem = widget.draft.problem..value = null;
    try {
      await f();
      return true;
    } on Object catch (e) {
      failed?.call();
      problem.value = wordsOf(e);
      return false;
    }
  }

  /// Says [text] and what was said about files with it.
  Future<bool> _say(String text, {bool after = false}) {
    final d = widget.draft, s = widget.store;
    final session = widget.session.id, agent = widget.agent.id;
    final with_ = d.remarks.said, files = d.enclosed.all;
    if (with_.isEmpty && files.isEmpty) {
      return _do(() async {
        await s.prompt(session, agent, text, key: d.keyFor(text), after: after);
        d.heard();
      }, failed: d.back);
    }
    final words = {for (final r in with_) r: r.words.text};
    final all = [if (text.isNotEmpty) text, for (final r in with_) r.text].join('\n\n');
    return _do(() async {
      final names = await d.enclosed.names(files);
      final key = d.keyFor(all, box: text, with_: names);
      await (names.isEmpty
          ? s.prompt(session, agent, all, key: key, after: after)
          : s.promptWith(session, agent, all, names, key: key, after: after));
      d.heard();
      d.enclosed.sent(files);
      // Only what was said goes: more may have been written since.
      if (d.text.text.trim() == text) d.text.clear();
      d.remarks.removeAll(with_.where((r) => r.words.text == words[r]));
    }, failed: d.back);
  }

  Future<void> _attach() async {
    final d = widget.draft, paths = await chooseFiles();
    if (!mounted) return;
    d.enclosed.files(widget.store, paths);
    d.focus.requestFocus();
  }

  /// Brings back what was said last and not heard, to be changed.
  void _last(Waiting w) => unawaited(
    _do(() async {
      try {
        writeAgain(
          widget.draft,
          await widget.store.takeBack(widget.session.id, widget.agent.id, w.item.id),
          w.item,
        );
      } on Failed catch (e) {
        if (e.code != 'heard') rethrow;
      }
    }),
  );

  /// When something said now is heard, in words. [later]: after the turn that is on.
  static String _when(AgentModel a, {required bool later}) => switch (a.hears) {
    _ when later => 'Heard after this turn',
    Hears.now => 'Heard while it works',
    Hears.decides => 'It decides when it hears it',
    _ => 'Heard as soon as it can be',
  };

  /// The models of the account, if they have not been asked for.
  void _look() {
    final c = widget.agent.execution.connection;
    // A program's account lists nothing.
    if (c == null || !runsAccounts(widget.store, widget.agent.execution.harness)) return;
    final s = widget.store, m = widget.agent.execution.model ?? '';
    unawaited(
      _do(() async {
        if (s.modelsOf(c) == null) await s.models(c);
        // One that is in no list: what can be said to it.
        if (infoOf(s, widget.agent.execution.harness, c, m) == null) await s.about(c, m);
      }),
    );
  }

  void _answer(RequestOpened r, Answer a, {String? words}) {
    setState(() => _answered.add(r.request));
    unawaited(
      _do(
        () => widget.store.answer(widget.session.id, r, a, words: words),
        failed: () => _answered.remove(r.request),
      ),
    );
  }

  /// The drafts of what is asked, where the window keeps none.
  Drafts? _mine;
  Drafts get _drafts => widget.drafts ?? (_mine ??= Drafts());

  @override
  void dispose() {
    _mine?.dispose();
    super.dispose();
  }

  List<Pick> _picks(QuestionOpened q, AskDrafts d) => [
    for (final (i, a) in q.asks.indexed)
      Pick(
        a.id,
        options: [
          for (final o in a.options)
            if (d.all[i].options.contains(o.id)) o.id,
        ],
        words: d.all[i].said.isEmpty ? null : d.all[i].said,
      ),
  ];

  /// What had been chosen for a question that nobody waits on is not lost: it can be said in words.
  void _keep(QuestionOpened q) {
    final d = _drafts.asked(q.question);
    if (d == null) return;
    final said = [
      for (final p in _picks(q, d))
        if (p.options.isNotEmpty || p.words != null) p,
    ];
    _drafts.done(q.question);
    if (said.isEmpty) return;
    // Its words become a person's here: what hides in them is spelled out, as it was on the card.
    final asks = [
      for (final a in q.asks)
        Ask(
          a.id,
          literal(a.text),
          options: [for (final o in a.options) AskOption(o.id, literal(o.label))],
        ),
    ];
    widget.draft
      ..add(saidOf(asks, said))
      ..problem.value =
          'It no longer waits for this answer. What you chose is below, to be sent as a message.';
  }

  void _reply(QuestionOpened q, AskDrafts d) {
    final said = _picks(q, d);
    setState(() => _answered.add(q.question));
    unawaited(() async {
      try {
        widget.draft.problem.value = null;
        await widget.store.reply(widget.session.id, q, said);
        // Until the host says that its agent has it, what was chosen is kept: that one may have
        // stopped waiting this moment.
        final m = widget.session;
        final open = m.questions.containsKey(q.question) || m.lapsed.contains(q);
        if (!open) _drafts.done(q.question);
      } on Failed catch (e) {
        if (!mounted) return;
        if (e.code == 'not_found') return _keep(q);
        setState(() => _answered.remove(q.question));
        widget.draft.problem.value = wordsOf(e);
      } on Object catch (e) {
        if (!mounted) return;
        setState(() => _answered.remove(q.question));
        widget.draft.problem.value = wordsOf(e);
      }
    }());
  }

  void _dismiss(QuestionOpened q) {
    setState(() => _answered.add(q.question));
    unawaited(
      _do(
        () => widget.store.dismiss(widget.session.id, q),
        failed: () => _answered.remove(q.question),
      ).then((ok) => ok ? _drafts.done(q.question) : null),
    );
  }

  Widget _model(BuildContext context, HostStore s, AgentModel a) {
    final x = a.execution, other = !runsAccounts(s, x.harness);
    Execution with_({Offer? to, String? effort, String? speed}) => Execution(
      harness: x.harness,
      provider: to == null ? x.provider : to.provider,
      model: to == null ? x.model : (to.byDefault ? null : to.model.id),
      connection: to == null ? x.connection : to.connection,
      effort: effort == null ? x.effort : (effort.isEmpty ? null : effort),
      environment: x.environment,
      speed: speed == null ? x.speed : (speed.isEmpty ? null : speed),
    );
    Future<bool> set(Execution e) => _do(() => s.setAgent(widget.session.id, a.id, execution: e));
    return ModelKey(
      s,
      Running(
        harness: x.harness,
        connection: x.connection,
        model: x.model ?? '',
        effort: x.effort ?? '',
        speed: x.speed ?? '',
        account: !other,
      ),
      of: a.id,
      keeps: true,
      onOpen: _look,
      onModel: (o) {
        // What cannot be said to the new one is not said to it.
        final m = o.model;
        unawaited(
          set(
            with_(
              to: o,
              effort: m.efforts.contains(x.effort) ? null : '',
              speed: m.speeds.contains(x.speed) ? null : '',
            ),
          ),
        );
        final all = PrefsScope.maybeOf(context);
        all?.value = all.value.using(o.key);
      },
      costs: (o) => a.items.isEmpty
          ? null
          : other && o.connection != x.connection
          // What was said stays with the account it was said on.
          ? 'The other account does not know this conversation: it begins anew there. Nothing is '
                'sent from one account to the other.'
          : 'The whole conversation has to be read again, none of it from the cache. Reasoning '
                'this model kept is not carried over.',
      onEffort: (v) => unawaited(set(with_(effort: v))),
      onSpeed: (v) => unawaited(set(with_(speed: v))),
      advanced: [
        if (PrefsScope.of(context).harnesses)
          ExecutionChoice(
            'Harness',
            [
              AxMenuItem(
                x.harness,
                oneLine(s.harnessName(x.harness), 40),
                detail: 'an agent keeps its harness',
                mark: markOf(null, null, x.harness),
              ),
            ],
            x.harness,
            (_) {},
          ),
      ],
    );
  }

  Widget _access(HostStore s, AgentModel a) {
    final x = a.execution;
    final program = s.harnesses.where((h) => h.id == x.harness).firstOrNull;
    return AccessKey(
      a.access ?? Access.ask,
      can: program?.access ?? Access.values,
      of: s.harnessName(x.harness),
      onChanged: (v) => unawaited(_do(() => s.setAgent(widget.session.id, a.id, access: v))),
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      widget.draft.problem,
      widget.draft.remarks,
      widget.draft.enclosed,
    ]),
    builder: (context, _) => _build(context, widget.draft.problem.value),
  );

  Widget _build(BuildContext context, String? problem) {
    final t = Ax.of(context), c = t.colors;
    final s = widget.store, a = widget.agent;
    final asked = [
      for (final r in widget.session.requests.values)
        if (r.opened.answerable == Answerable.live && !_answered.contains(r.opened.request))
          r.opened,
    ];
    // What another agent asks is asked where that agent is; here only that it does.
    final mine = [
      for (final r in asked)
        if (r.agent == a.id || !widget.session.agents.containsKey(r.agent)) r,
    ];
    // What it wants to know, and nothing that is allowed (SI-2).
    final wonders = [
      for (final q in widget.session.questions.values)
        if (q.asks.isNotEmpty && !_answered.contains(q.question)) q,
    ];
    final its = [
      for (final q in wonders)
        if (q.agent == a.id || !widget.session.agents.containsKey(q.agent)) q,
    ];
    final others = {
      for (final r in asked)
        if (!mine.contains(r)) r.agent,
      for (final q in wonders)
        if (!its.contains(q)) q.agent,
    };
    // Put back because nobody had answered when the window closed, and said all the same.
    if (widget.draft.unsure) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) widget.draft.told(a.named.contains);
      });
    }
    for (final q in widget.session.lapsed) {
      if (q.agent != a.id || !(_drafts.asked(q.question)?.begun ?? false)) continue;
      WidgetsBinding.instance.addPostFrameCallback((_) => mounted ? _keep(q) : null);
    }
    final d = widget.draft, plain = d.remarks.said.isEmpty && d.enclosed.isEmpty;
    final works = atWork(a);
    // Where there is no choice, none is offered.
    final chooses = works && a.hears != Hears.after;
    final after = chooses && PrefsScope.of(context).afterTurn;
    final last = a.waits.where((w) => !w.others).lastOrNull;
    final first = mine.firstOrNull;
    return LayoutBuilder(
      builder: (context, box) => Padding(
        padding: EdgeInsets.fromLTRB(
          AxSpace.beside(box.maxWidth),
          0,
          AxSpace.beside(box.maxWidth),
          16,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            if (first != null && widget.live)
              Padding(
                padding: const EdgeInsets.only(bottom: 8),
                child: RequestBar(
                  key: ValueKey(first.request),
                  RequestView(
                    agent: widget.session.agents[first.agent]?.name ?? 'An agent',
                    what: first.what,
                    subject: first.subject,
                    scope: first.scope,
                    always: first.session ? 'Allow for this session' : null,
                    id: first.request,
                  ),
                  room: widget.room,
                  waiting: mine.length - 1,
                  onOnce: () => _answer(first, Answer.once),
                  onAlways: () => _answer(first, Answer.session),
                  onDeny: () => _answer(first, Answer.deny),
                  onDenyWith: (words) => _answer(first, Answer.deny, words: words),
                ),
              ),
            // Whether it may go on comes before which way.
            if (its.firstOrNull case final q? when first == null && widget.live)
              Padding(
                padding: const EdgeInsets.only(bottom: 8),
                child: Builder(
                  builder: (context) {
                    final d = _drafts.ask(q.question, q.asks.length);
                    return AskCard(
                      key: ValueKey(q.question),
                      agent: widget.session.agents[q.agent]?.name ?? 'An agent',
                      asks: [
                        for (final x in q.asks)
                          AskView(
                            x.id,
                            x.text,
                            [for (final o in x.options) (o.id, o.label, o.detail)],
                            head: x.head,
                            many: x.many,
                            own: x.own,
                          ),
                      ],
                      draft: d,
                      room: widget.room,
                      waiting: its.length - 1,
                      onAnswer: () => _reply(q, d),
                      onDismiss: () => _dismiss(q),
                    );
                  },
                ),
              ),
            if (widget.live)
              for (final id in others)
                Padding(
                  padding: const EdgeInsets.only(bottom: 8),
                  child: Row(
                    children: [
                      const AxLamp(AgentState.asking),
                      const SizedBox(width: 8),
                      Expanded(
                        child: Text(
                          '${oneLine(literal(widget.session.agents[id]!.name), 60)} is waiting for you',
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: t.type.ui.ink(c.ink2),
                        ),
                      ),
                      if (widget.onAgent case final go?)
                        AxButton(label: 'Review', onPressed: () => go(id)),
                    ],
                  ),
                ),
            if (a.limit case final l? when !works)
              Padding(padding: const EdgeInsets.only(bottom: 10), child: LimitLine(l)),
            // How a run failed is said once, by the conversation.
            if (problem case final p?)
              Semantics(
                liveRegion: true,
                child: Padding(
                  padding: const EdgeInsets.only(bottom: 10),
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      const Padding(
                        padding: EdgeInsets.only(top: 3),
                        child: AxLamp(AgentState.failed),
                      ),
                      const SizedBox(width: 9),
                      Expanded(
                        child: Text(
                          visible(cutTo(p, 600)),
                          maxLines: 4,
                          overflow: TextOverflow.ellipsis,
                          style: t.type.ui.ink(c.faultText),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            if (widget.live && widget.session.brought?.agent == a.id)
              OriginalNote(s, widget.session, key: ValueKey(('original', widget.session.id))),
            if (PrefsScope.of(context).keepDrafts)
              ListenableBuilder(
                listenable: widget.draft.text,
                builder: (context, _) => !widget.draft.tooLong
                    ? const SizedBox.shrink()
                    : Padding(
                        padding: const EdgeInsets.only(bottom: 8),
                        child: Text(
                          'This is too long to be kept when the window closes.',
                          style: t.type.label.ink(c.ink3),
                        ),
                      ),
              ),
            Composer(
              key: ValueKey(a.id),
              placeholder: a.loop
                  ? 'This agent ran in Axiom\'s own loop, which is no more. It can be read, and '
                        'not spoken to.'
                  : works
                  ? 'Message ${a.name}. ${_when(a, later: after || !chooses)}'
                  : 'Message ${a.name}',
              action: after || works && !chooses ? 'Queue' : 'Send',
              enabled: widget.live && !a.loop,
              onStop: widget.onStop,
              header: plain
                  ? null
                  : Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        if (d.remarks.said.isNotEmpty)
                          RemarksKey(d.remarks, onReview: widget.onReview),
                        EnclosedRow(d.enclosed, s, onInline: d.add, onEmpty: d.focus.requestFocus),
                      ],
                    ),
              ready: plain ? null : true,
              onAttach: !widget.live || a.loop ? null : () => unawaited(_attach()),
              onLong: !widget.live || a.loop ? null : (text) => d.enclosed.pasted(s, text),
              stops: switch (widget.session.begunBy(a)) {
                [] => null,
                [final b] => oneLine(literal(b.name), 24),
                final all => 'the ${all.length} it started',
              },
              leading: [
                // What it runs on, and what it may do, cannot be changed either.
                if (!a.loop) ...[_model(context, s, a), _access(s, a)],
                if ((a.context ?? a.contextUsed) != null)
                  ContextGauge(
                    ContextView(
                      share: a.context,
                      used: a.contextUsed,
                      window: a.contextWindow,
                      provenance: switch (a.contextKnown) {
                        Known.reported => Provenance.reported,
                        Known.measured => Provenance.measured,
                        Known.estimated => Provenance.estimated,
                        Known.unknown => Provenance.unknown,
                      },
                    ),
                  ),
              ],
              controller: widget.draft.text,
              focus: widget.draft.focus,
              onSubmit: (s) => _say(s, after: after),
              onOther: chooses ? (s) => _say(s, after: !after) : null,
              completes: _Named(s, widget.session, a, widget.changed),
              onLast: last == null || !widget.live ? null : () => _last(last),
              earlier: () => widget.agent.said,
            ),
          ],
        ),
      ),
    );
  }
}
