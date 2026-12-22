/// The wire, as Dart sees it. `engine/crates/proto` is the source; `test/host/proto_test.dart`
/// decodes what it writes, so the two cannot drift apart unnoticed.
library;

import 'arranged.dart';
import 'earlier.dart';
import 'filled.dart';
import 'limits.dart';
import 'terminal_modes.dart';
import 'told.dart';

export 'awake.dart';
export 'limits.dart';
export 'terminal_modes.dart';
export 'told.dart';
export 'report.dart';
export 'usage.dart';

part 'attached.dart';
part 'prompts.dart';
part 'questions.dart';

const int protocol = 1;

T _enum<T extends Enum>(List<T> all, Object? v, T other) =>
    all.where((e) => e.name == v).firstOrNull ?? other;

enum AgentPhase { waiting, running, asking, paused, done, failed, unknown }

enum Outcome { completed, failed, cancelled, interrupted, unknown }

enum ItemKind { prompt, prose, reasoning, tool, notice, plan, unknown }

/// What an agent may do without asking.
enum Access { read, ask, work, unknown }

/// What a person answers.
enum Answer { once, session, deny }

enum Known { reported, measured, estimated, unknown }

/// What a figure is the sum of. [session] is a running total.
enum Covers { answer, turn, session, unknown }

/// Who is paid, and how. At [plan], a cost is what it would have been by use.
enum Lane { key, plan, program, open, unknown }

enum Answerable { live, message, no, unknown }

typedef Json = Map<String, Object?>;

class Execution {
  const Execution({
    required this.harness,
    this.provider,
    this.model,
    this.connection,
    this.effort,
    this.environment,
    this.speed,
  });
  Execution.decode(Json j)
    : harness = j['harness']! as String,
      provider = j['provider'] as String?,
      model = j['model'] as String?,
      connection = j['connection'] as String?,
      effort = j['effort'] as String?,
      environment = j['environment'] as String?,
      speed = j['speed'] as String?;
  final String harness;
  final String? provider, model, connection, effort, environment;

  /// How fast it is, where that can be told.
  final String? speed;

  Json encode() => {
    'harness': harness,
    'provider': ?provider,
    'model': ?model,
    'connection': ?connection,
    'effort': ?effort,
    'environment': ?environment,
    'speed': ?speed,
  };
}

/// An account, a key or a server: one way to reach a provider.
class Connection {
  const Connection(
    this.id,
    this.name,
    this.provider, {
    this.url,
    this.secret = false,
    this.lasts = false,
    this.signIn,
    this.problem,
  });
  Connection.decode(Json j)
    : id = j['id']! as String,
      name = j['name']! as String,
      provider = j['provider']! as String,
      url = j['url'] as String?,
      secret = j['secret'] as bool? ?? false,
      lasts = j['lasts'] as bool? ?? false,
      signIn = j['sign_in'] as String?,
      problem = j['problem'] as String?;

  /// Why it cannot be used, as of a ChatGPT plan that was signed in to before decision 0023.
  final String? problem;

  /// A plan that was signed in to here, when Axiom's own loop ran on it: it can only be removed.
  bool get plan => provider == 'chatgpt';

  /// Of an account of a program of the person's own: the command they sign in with, in a terminal.
  final String? signIn;
  final String id, name, provider;
  final String? url;

  /// Whether it has a secret, and whether the system keeps it when the host stops. The secret itself
  /// never comes back.
  final bool secret, lasts;
}

/// What has been changed in a folder since its last commit.
class Changes {
  const Changes({
    this.repository = false,
    this.branch,
    this.files = const [],
    this.diff = '',
    this.whole = true,
    this.repositories = const [],
    this.shown,
    this.upstream,
    this.ahead,
    this.behind,
    this.against,
    this.defaultBranch,
    this.hooks = false,
    this.remote,
    this.remoteUrl,
  });
  Changes.decode(Json j)
    : repository = j['repository']! as bool,
      branch = j['branch'] as String?,
      files = [
        for (final f in j['files']! as List<Object?>)
          Changed(
            (f! as Json)['path']! as String,
            (f as Json)['what']! as String,
            digest: f['digest'] as String?,
            kept: f['kept'] as String?,
          ),
      ],
      diff = j['diff']! as String,
      whole = j['whole']! as bool,
      repositories = [
        for (final r in j['repositories'] as List<Object?>? ?? const []) r! as String,
      ],
      shown = j['shown'] as String?,
      upstream = j['upstream'] as String?,
      ahead = j['ahead'] as int?,
      behind = j['behind'] as int?,
      against = j['against'] as String?,
      defaultBranch = j['default_branch'] as String?,
      hooks = j['hooks'] == true,
      remote = j['remote'] as String?,
      remoteUrl = j['remote_url'] as String?;
  final bool repository, whole;
  final String? branch;
  final List<Changed> files;
  final String diff;

  /// The repositories in the folder: `''` is its own.
  final List<String> repositories;

  /// Which of them this is of.
  final String? shown;

  /// What the branch follows, and how far apart they were at the last fetch.
  final String? upstream;
  final int? ahead, behind;

  /// What it is compared with, if not the last commit.
  final String? against;
  final String? defaultBranch;

  /// The repository has hooks, which Axiom does not run.
  final bool hooks;
  final String? remote, remoteUrl;
}

/// A commit, as the log says it.
class CommitInfo {
  const CommitInfo(this.id, this.author, this.at, this.subject);
  CommitInfo.decode(Json j)
    : id = j['id']! as String,
      author = j['author']! as String,
      at = j['at']! as int,
      subject = j['subject']! as String;
  final String id, author, subject;

  /// Seconds since 1970.
  final int at;
}

/// One commit, with what it changed.
class CommitShown {
  const CommitShown(this.commit, this.message, this.diff, {this.whole = true});
  CommitShown.decode(Json j)
    : commit = CommitInfo.decode(j['commit']! as Json),
      message = j['message']! as String,
      diff = j['diff']! as String,
      whole = j['whole']! as bool;
  final CommitInfo commit;
  final String message, diff;
  final bool whole;
}

/// What a commit came to.
class Committed {
  const Committed(
    this.commit, {
    this.branch,
    this.hooks = false,
    this.unsigned = false,
    this.changed = const [],
  });
  Committed.decode(Json j)
    : commit = CommitInfo.decode(j['commit']! as Json),
      branch = j['branch'] as String?,
      hooks = j['hooks'] == true,
      unsigned = j['unsigned'] == true,
      changed = [for (final c in j['changed'] as List<Object?>? ?? const []) c! as String];
  final CommitInfo commit;
  final String? branch;
  final bool hooks, unsigned;
  final List<String> changed;
}

/// The model that writes short texts (decision 0023), and where what it is sent goes (PR-2): an
/// account with a key, or a server on this computer.
class TextsModel {
  const TextsModel(this.connection, this.name, this.provider, this.model, {this.url});
  TextsModel.decode(Json j)
    : connection = j['connection']! as String,
      name = j['name']! as String,
      provider = j['provider']! as String,
      url = j['url'] as String?,
      model = j['model']! as String;
  final String connection, provider, model;

  /// The account's, as its person named it.
  final String name;

  /// Of a server of the person's own; none for a provider's own address.
  final String? url;
}

/// A commit message the model for short texts wrote (W-43). Nothing was committed.
class Suggested {
  const Suggested(this.message, this.to, {this.whole = true, this.left = const []});
  Suggested.decode(Json j)
    : message = j['message']! as String,
      to = TextsModel.decode(j['to']! as Json),
      whole = j['whole'] != false,
      left = [
        for (final l in (j['left'] as List<Object?>? ?? const []).cast<Json>())
          (path: l['path']! as String, why: l['why']! as String),
      ];
  final String message;

  /// Where the diff and the subjects were sent.
  final TextsModel to;

  /// All of the diff was sent; false: it was cut at the host's limit.
  final bool whole;

  /// Files that were chosen and not sent, each with why.
  final List<({String path, String why})> left;
}

class Changed {
  const Changed(this.path, this.what, {this.digest, this.kept});
  final String path, what;

  /// Of what is there now; none if there is nothing, or it is too large to commit from here.
  final String? digest;

  /// Why what is in it is given to no model, if it is not.
  final String? kept;
}

/// A file of a folder, for its person to read.
class FileText {
  const FileText(
    this.path, {
    this.size = 0,
    this.digest = '',
    this.kind = 'text',
    this.text,
    this.image,
    this.bytes,
    this.whole = true,
  });
  FileText.decode(Json j)
    : path = j['path']! as String,
      size = j['size']! as int,
      digest = j['digest']! as String,
      kind = j['kind']! as String,
      text = j['text'] as String?,
      image = j['image'] as String?,
      bytes = j['bytes'] as String?,
      whole = j['whole']! as bool;
  final String path, digest;
  final int size;

  /// `text`, `image` or `other`.
  final String kind;
  final String? text;

  /// Of a picture: what kind it is, and its bytes in base64.
  final String? image, bytes;
  final bool whole;
}

/// What a folder of a folder holds.
class FileList {
  const FileList(this.path, this.entries, {this.hidden = 0, this.whole = true});
  FileList.decode(Json j)
    : path = j['path']! as String,
      entries = [
        for (final e in j['entries']! as List<Object?>)
          FileEntry((e! as Json)['name']! as String, folder: (e as Json)['folder'] == true),
      ],
      hidden = j['hidden'] as int? ?? 0,
      whole = j['whole']! as bool;
  final String path;
  final List<FileEntry> entries;
  final int hidden;
  final bool whole;
}

class FileEntry {
  const FileEntry(this.name, {this.folder = false});
  final String name;
  final bool folder;
}

/// Lines found in a folder's files.
class FoundLines {
  const FoundLines(this.hits, {this.files = 0, this.unread = 0, this.whole = true, this.ended});
  FoundLines.decode(Json j)
    : hits = [
        for (final h in j['hits']! as List<Object?>)
          Hit((h! as Json)['path']! as String, (h as Json)['line']! as int, h['text']! as String),
      ],
      files = j['files']! as int,
      unread = j['unread'] as int? ?? 0,
      whole = j['whole']! as bool,
      ended = j['ended'] as String?;
  final List<Hit> hits;
  final int files, unread;
  final bool whole;
  final String? ended;
}

class Hit {
  const Hit(this.path, this.line, this.text);
  final String path, text;
  final int line;
}

/// What an agent's program runs now (W-38): one for each, with `job` 0 and the program's name as
/// [command]. Until decision 0023, also the commands Axiom's own agents left running.
class JobInfo {
  const JobInfo(
    this.session,
    this.agent,
    this.job,
    this.command, {
    this.age = 0,
    this.ended,
    this.last = '',
    this.processes = const [],
  });
  JobInfo.decode(Json j)
    : session = j['session']! as String,
      agent = j['agent']! as String,
      job = j['job']! as int,
      command = j['command']! as String,
      age = j['age']! as int,
      ended = j['ended'] as String?,
      last = j['last']! as String,
      processes = [
        for (final p in j['processes'] as List<Object?>? ?? const [])
          ProcessInfo.decode(p! as Json),
      ];
  final String session, agent, command, last;
  final int job, age;
  final String? ended;

  /// What it runs now, the first one first.
  final List<ProcessInfo> processes;
}

/// One process of what an agent runs.
class ProcessInfo {
  const ProcessInfo(
    this.pid,
    this.name, {
    this.parent = 0,
    this.cpuMs = 0,
    this.memory = 0,
    this.orphan = false,
    this.ports = const [],
  });
  ProcessInfo.decode(Json j)
    : pid = j['pid']! as int,
      parent = j['parent']! as int,
      name = j['name']! as String,
      cpuMs = j['cpu_ms']! as int,
      memory = j['memory']! as int,
      orphan = j['orphan'] == true,
      ports = [for (final p in j['ports'] as List<Object?>? ?? const []) p! as int];
  final int pid, parent, cpuMs, memory;
  final String name;

  /// What it serves on this computer's loopback address.
  final List<int> ports;

  /// Its parent has ended.
  final bool orphan;
}

/// A folder as its person has named and set it up.
class FolderInfo {
  const FolderInfo(
    this.id,
    this.path, {
    this.name,
    this.pinned = false,
    this.execution,
    this.access,
    this.commands = const [],
    this.moved = false,
  });
  FolderInfo.decode(Json j)
    : id = j['id']! as String,
      path = j['path']! as String,
      name = j['name'] as String?,
      pinned = j['pinned'] == true,
      execution = j['execution'] == null ? null : Execution.decode(j['execution']! as Json),
      access = j['access'] == null
          ? null
          : Access.values.asNameMap()[j['access']] ?? Access.unknown,
      commands = [
        for (final c in j['commands'] as List<Object?>? ?? const [])
          FolderCommand.decode(c! as Json),
      ],
      moved = j['moved'] == true;
  final String id, path;
  final String? name;
  final bool pinned, moved;
  final Execution? execution;
  final Access? access;
  final List<FolderCommand> commands;

  /// As a call says all of it anew.
  Json encode() => {
    'path': path,
    'name': ?name,
    if (pinned) 'pinned': true,
    if (execution case final x?) 'execution': x.encode(),
    if (access case final a? when a != Access.unknown) 'access': a.name,
    if (commands.isNotEmpty) 'commands': [for (final c in commands) c.encode()],
  };

  FolderInfo copyWith({
    String? name,
    bool clearName = false,
    bool? pinned,
    Execution? execution,
    Access? access,
    bool clearStart = false,
    List<FolderCommand>? commands,
  }) => FolderInfo(
    id,
    path,
    name: clearName ? null : name ?? this.name,
    pinned: pinned ?? this.pinned,
    execution: clearStart ? null : execution ?? this.execution,
    access: clearStart ? null : access ?? this.access,
    commands: commands ?? this.commands,
  );
}

/// What runs in a folder by a key.
class FolderCommand {
  const FolderCommand(this.name, this.command, {this.icon, this.key});
  FolderCommand.decode(Json j)
    : name = j['name']! as String,
      command = j['command']! as String,
      icon = j['icon'] as String?,
      key = j['key'] as int?;
  final String name, command;
  final String? icon;
  final int? key;
  Json encode() => {'name': name, 'command': command, 'icon': ?icon, 'key': ?key};
}

/// An editor of the person's own.
class EditorInfo {
  const EditorInfo(this.id, this.name, this.path);
  EditorInfo.decode(Json j)
    : id = j['id']! as String,
      name = j['name']! as String,
      path = j['path']! as String;
  final String id, name, path;
}

/// A person's own terminal.
/// An agent's browser (decision 0021): one page, of what its jobs serve.
class BrowserInfo {
  const BrowserInfo(this.session, this.agent, this.url, this.title, {this.person = false});
  BrowserInfo.decode(Json j)
    : session = j['session']! as String,
      agent = j['agent']! as String,
      url = j['url']! as String,
      title = j['title']! as String,
      person = j['person'] == true;
  final String session, agent, url, title;

  /// Its person holds it: the agent waits.
  final bool person;
}

/// What a person is shown of an agent's browser: a picture of the page, never the page (SI-14).
class BrowserView {
  const BrowserView({
    this.version = 0,
    this.frame,
    this.width = 0,
    this.height = 0,
    this.url = '',
    this.title = '',
    this.person = false,
    this.dark = false,
    this.loading = false,
    this.refused = const [],
    this.ended,
  });
  BrowserView.decode(Json j)
    : version = j['version']! as int,
      frame = j['frame'] as String?,
      width = j['width']! as int,
      height = j['height']! as int,
      url = j['url']! as String,
      title = j['title']! as String,
      person = j['person'] == true,
      dark = j['dark'] == true,
      loading = j['loading'] == true,
      refused = [for (final r in j['refused'] as List<Object?>? ?? const []) r! as String],
      ended = j['ended'] as String?;
  final int version, width, height;

  /// JPEG, in base64.
  final String? frame;
  final String url, title;
  final bool person, dark, loading;

  /// What the page asked for and was refused, last first.
  final List<String> refused;
  final String? ended;
}

/// What a person pointed at on an agent's page. All of it is the page's (SI-17).
class Pointed {
  const Pointed(this.selector, this.text, this.styles, this.rect, this.url, {this.picture});
  Pointed.decode(Json j)
    : selector = j['selector']! as String,
      text = j['text']! as String,
      styles = [
        for (final s in j['styles']! as List<Object?>)
          ((s! as List<Object?>)[0]! as String, (s as List<Object?>)[1]! as String),
      ],
      rect = [for (final r in j['rect']! as List<Object?>) (r! as num).toDouble()],
      url = j['url']! as String,
      picture = j['picture'] as String?;
  final String selector, text, url;
  final List<(String, String)> styles;

  /// Left, top, width, height.
  final List<double> rect;

  /// PNG, in base64.
  final String? picture;
}

class TerminalInfo {
  const TerminalInfo(this.terminal, this.session, this.title, {this.busy = false, this.ended});
  TerminalInfo.decode(Json j)
    : terminal = j['terminal']! as String,
      session = j['session']! as String,
      title = j['title']! as String,
      busy = j['busy'] == true,
      ended = j['ended'] as String?;
  final String terminal, session, title;

  /// Something other than its shell runs in front.
  final bool busy;
  final String? ended;
}

/// What a terminal shows, as the host's emulator keeps it.
class Screen {
  const Screen(
    this.terminal, {
    this.version = 0,
    this.cols = 80,
    this.rows = const [],
    this.cursor,
    this.title = '',
    this.back = 0,
    this.mostBack = 0,
    this.appCursor = false,
    this.bracketed = false,
    this.alternate = false,
    this.mouse = Mouse.none,
    this.sgr = false,
    this.ended,
  });
  Screen.decode(Json j)
    : terminal = j['terminal']! as String,
      version = j['version']! as int,
      cols = j['cols']! as int,
      rows = [
        for (final r in j['rows']! as List<Object?>)
          [for (final s in r! as List<Object?>) Span.decode(s! as Json)],
      ],
      cursor = switch (j['cursor']) {
        [final int r, final int c] => (r, c),
        _ => null,
      },
      title = j['title']! as String,
      back = j['back'] as int? ?? 0,
      mostBack = j['most_back'] as int? ?? 0,
      appCursor = j['app_cursor'] == true,
      bracketed = j['bracketed'] == true,
      alternate = j['alternate'] == true,
      mouse = Mouse.of(j['mouse']),
      sgr = j['sgr'] == true,
      ended = j['ended'] as String?;
  final String terminal, title;
  final int version, cols, back, mostBack;
  final List<List<Span>> rows;

  /// Row and column, from 0.
  final (int, int)? cursor;

  /// Arrow keys as an application has them; pasted text marked.
  final bool appCursor, bracketed;

  /// A program has the whole screen: there is nothing to scroll back through.
  final bool alternate;

  /// What the program wants to be told of the mouse; and whether without a limit of columns.
  final Mouse mouse;
  final bool sgr;
  final String? ended;

  /// Its text, a line for each row.
  String get text => [for (final r in rows) r.map((s) => s.text).join()].join('\n');
}

/// Text of one look: colours as `0`..`255` or `#rrggbb`.
class Span {
  const Span(this.text, {this.fg, this.bg, this.style = 0});
  Span.decode(Json j)
    : text = j['text']! as String,
      fg = j['fg'] as String?,
      bg = j['bg'] as String?,
      style = j['style'] as int? ?? 0;
  final String text;
  final String? fg, bg;

  /// Bold 1, dim 2, italic 4, underlined 8, inverse 16.
  final int style;
}

/// What an agent has changed in its own copy of the folder.
class CopyChanges {
  const CopyChanges({
    this.made = false,
    this.files = const [],
    this.whole = true,
    this.ignored = 0,
    this.odd = 0,
    this.back,
  });
  CopyChanges.decode(Json j)
    : made = j['made']! as bool,
      files = [for (final f in j['files']! as List<Object?>) CopyFile.decode(f! as Json)],
      whole = j['whole']! as bool,
      ignored = j['ignored'] as int? ?? 0,
      odd = j['odd'] as int? ?? 0,
      back = switch (j['back']) {
        {'id': final String id, 'files': final int n} => (id, n),
        _ => null,
      };

  /// There is one: it has been spoken to.
  final bool made, whole;
  final List<CopyFile> files;

  /// What git ignores and only the copy has, and what cannot be listed or was not copied.
  final int ignored, odd;

  /// The last that was brought in, and for how many files that can be put back.
  final (String, int)? back;
}

class CopyFile extends Changed {
  const CopyFile(
    super.path,
    super.what, {
    super.digest,
    super.kept,
    this.run = false,
    this.there,
    this.diff,
    this.clash = false,
    this.unsettled = false,
    this.never,
    this.runs = false,
    this.others = const [],
  });
  CopyFile.decode(Json j)
    : run = j['run'] as bool? ?? false,
      there = j['there'] as String?,
      diff = j['diff'] as String?,
      clash = j['clash'] as bool? ?? false,
      unsettled = j['unsettled'] as bool? ?? false,
      never = j['never'] as String?,
      runs = j['runs'] as bool? ?? false,
      others = [for (final o in j['others'] as List<Object?>? ?? const []) o! as String],
      super(
        j['path']! as String,
        j['what']! as String,
        digest: j['digest'] as String?,
        kept: j['kept'] as String?,
      );

  /// What the folder has now; null if it has none. The copy's is [digest].
  final String? there;

  /// It can be run.
  final bool run;

  /// What bringing it in would do to the folder; null if that cannot be shown.
  final String? diff;

  /// The folder's own has changed too: it is not brought in.
  final bool clash;

  /// The folder's own had changed too when the copy was brought up to date, and its agent has not
  /// touched it since.
  final bool unsettled;

  /// Why it is never brought in.
  final String? never;

  /// It runs when someone builds, tests or installs.
  final bool runs;

  /// Other agents that have changed it in their own copies.
  final List<String> others;
  bool get can => !clash && never == null;

  /// Without anything that somebody should look at first.
  bool get plain => can && !runs && !unsettled && diff != null;

  /// As it was shown.
  Json encode() => {'path': path, 'digest': ?digest, if (run) 'run': true, 'there': ?there};
}

/// What was done, and what was not, each with why.
class Moved {
  const Moved(this.done, this.left);
  Moved.decode(Json j, String done)
    : done = [for (final f in j[done]! as List<Object?>) f! as String],
      left = leftOf(j);
  static List<(String, String)> leftOf(Json j) => [
    for (final f in j['left']! as List<Object?>)
      ((f! as Json)['path']! as String, (f as Json)['why']! as String),
  ];
  final List<String> done;
  final List<(String, String)> left;
}

/// What it is that waits: whether an agent may do something, what one wants to know, or what one came
/// to that nobody has seen.
enum Need { asks, question, failed, limit, cut, finished, unknown }

/// Something that waits for a person, wherever it is.
class Waits {
  const Waits(
    this.session,
    this.title,
    this.agent,
    this.name,
    this.request,
    this.what,
    this.subject,
    this.at, {
    this.need = Need.asks,
    this.resetsAt,
    this.question = '',
    this.run,
    this.snoozed = false,
  });
  Waits.decode(Json j)
    : need = _enum(Need.values, j['need'] ?? 'asks', Need.unknown),
      session = j['session']! as String,
      title = j['title']! as String,
      agent = j['agent']! as String,
      name = j['name']! as String,
      request = j['request'] as String? ?? '',
      question = j['question'] as String? ?? '',
      what = j['what'] as String? ?? '',
      subject = j['subject']! as String,
      at = j['at']! as int,
      resetsAt = j['resets_at'] as int?,
      run = j['run'] as String?,
      snoozed = j['snoozed'] as bool? ?? false;
  final Need need;

  /// Of a limit: when it resets, if that is known.
  final int? resetsAt;

  /// An answer is waited for.
  bool get open => need == Need.asks || need == Need.question;

  /// Of what was cut short: the run that can be gone on with.
  final String? run;

  /// Its person wants to hear of it later.
  final bool snoozed;

  /// [subject]: how it begins. All of it is where it is asked.
  final String session, title, agent, name, request, question, what, subject;
  final int at;
}

/// A program of the person's own that the host can drive.
class HarnessInfo {
  const HarnessInfo(
    this.id,
    this.name, {
    this.program,
    this.problem,
    this.needsTrust = false,
    this.accountsNeedTrust = false,
    this.access = const [],
    this.accounts,
    this.effort = false,
    this.tellsLimits = false,
    this.own = false,
    this.runs = const [],
    this.chosen = false,
    this.install,
    this.asks = false,
  });
  HarnessInfo.decode(Json j)
    : id = j['id']! as String,
      name = j['name']! as String,
      program = j['program'] as String?,
      problem = j['problem'] as String?,
      needsTrust = j['needs_trust'] as bool? ?? true,
      accountsNeedTrust = j['accounts_need_trust'] as bool? ?? true,
      accounts = j['accounts'] as String?,
      effort = j['effort'] as bool? ?? false,
      tellsLimits = j['tells_limits'] as bool? ?? false,
      own = j['own'] as bool? ?? false,
      runs = [for (final p in j['runs'] as List<Object?>? ?? const []) p! as String],
      chosen = j['chosen'] as bool? ?? false,
      install = j['install'] as String?,
      asks = j['asks'] as bool? ?? false,
      access = [
        for (final a in j['access'] as List<Object?>? ?? const [])
          _enum(Access.values, a, Access.unknown),
      ];
  final String id, name;

  /// Null if it is not there or may not be started; then [problem] says why.
  final String? program, problem;

  /// It can ask its person something, whatever its access.
  final bool asks;

  /// Its person added it themself.
  final bool own;

  /// It can be told how hard to try.
  final bool effort;

  /// It may say how much of its account's plan is used, while it runs.
  final bool tellsLimits;

  /// What an account of it beside the first is called as a provider, if there can be any.
  final String? accounts;

  /// It cannot be told to ignore a folder's own settings for it.
  final bool needsTrust;

  /// Nor where it runs the model of an account, as Axiom sets it up for that.
  final bool accountsNeedTrust;
  final List<Access> access;

  /// The providers whose accounts it can run the models of (decision 0023); none: only its own.
  final List<String> runs;
  bool get runsAccounts => runs.isNotEmpty;

  /// It is the one that runs them.
  final bool chosen;

  /// Not there: what its own documentation has a person type to install it.
  final String? install;
}

/// How a program is started, as its person has said it, of it or of one account of it.
class ProgramInfo {
  const ProgramInfo(
    this.harness, {
    this.account,
    this.name,
    this.path,
    this.args = const [],
    this.vars = const [],
  });
  ProgramInfo.decode(Json j)
    : harness = j['harness']! as String,
      account = j['account'] as String?,
      name = j['name'] as String?,
      path = j['path'] as String?,
      args = [for (final a in j['args'] as List<Object?>? ?? const []) a! as String],
      vars = [for (final v in j['vars'] as List<Object?>? ?? const []) VarInfo.decode(v! as Json)];
  final String harness;
  final String? account, name, path;
  final List<String> args;
  final List<VarInfo> vars;
}

class VarInfo {
  const VarInfo(this.name, {this.value, this.lasts = false});
  VarInfo.decode(Json j)
    : name = j['name']! as String,
      value = j['value'] as String?,
      lasts = j['lasts'] as bool? ?? false;
  final String name;

  /// Null: it is a secret, and not shown.
  final String? value;

  /// It is there when the host has been restarted.
  final bool lasts;
}

/// A variable a program is to be given; without a value, the secret that is there stays.
class VarSet {
  const VarSet(this.name, {this.value, this.secret = false});
  final String name;
  final String? value;
  final bool secret;
  Json encode() => {'name': name, 'value': ?value, 'secret': secret};
}

/// What a provider says of a model.
class ModelInfo {
  const ModelInfo(
    this.id, {
    this.name,
    this.context,
    this.efforts = const [],
    this.defaultEffort,
    this.speeds = const [],
  });
  ModelInfo.decode(Json j)
    : id = j['id']! as String,
      name = j['name'] as String?,
      context = j['context'] as int?,
      efforts = [for (final e in j['efforts'] as List<Object?>? ?? const []) e! as String],
      defaultEffort = j['default_effort'] as String?,
      speeds = [for (final e in j['speeds'] as List<Object?>? ?? const []) e! as String];

  /// How hard it can be told to try, the least first; how fast it can be beside the standard.
  final List<String> efforts, speeds;

  /// Which of [efforts] it tries at when it is told none, where that is said.
  final String? defaultEffort;

  final String id;
  final String? name;
  final int? context;
}

/// What a provider or a program has said of the models it has.
class ModelList {
  const ModelList(this.harness, this.connection, this.at, this.models);
  ModelList.decode(Json j)
    : harness = j['harness']! as String,
      connection = j['connection'] as String?,
      at = j['at']! as int,
      models = [for (final m in j['models']! as List<Object?>) ModelInfo.decode(m! as Json)];
  final String harness;
  final String? connection;

  /// When, or 0 if it is from its documentation.
  final int at;
  final List<ModelInfo> models;
}

enum LimitUnit { count, bytes, seconds, unknown }

/// A limit the host keeps: of what, and what it limits, in its own words.
class HostLimit {
  const HostLimit(this.of, this.what, this.most, this.unit);
  HostLimit.decode(Json j)
    : of = j['of']! as String,
      what = j['what']! as String,
      most = j['most'] as int?,
      unit = _enum(LimitUnit.values, j['unit'], LimitUnit.unknown);
  final String of, what;

  /// Null: there is none.
  final int? most;
  final LimitUnit unit;

  /// In the largest unit it is a whole number of.
  String get amount {
    final n = most;
    if (n == null) return 'No limit';
    String? whole(List<(int, String)> of) {
      for (final (size, name) in of) {
        if (n == 0 || n % size != 0) continue;
        final k = n ~/ size;
        return name.endsWith('B') || k == 1 ? '$k $name' : '$k ${name}s';
      }
      return null;
    }

    final named = switch (unit) {
      LimitUnit.bytes => whole([(1 << 30, 'GiB'), (1 << 20, 'MiB'), (1 << 10, 'KiB'), (1, 'B')]),
      LimitUnit.seconds => whole([(3600, 'hour'), (60, 'minute'), (1, 'second')]),
      LimitUnit.count || LimitUnit.unknown => null,
    };
    return named ?? '$n'.replaceAllMapped(RegExp(r'\B(?=(\d{3})+$)'), (_) => '\u{a0}');
  }
}

class Usage {
  Usage.decode(Json j)
    : prompt = j['prompt'] as int?,
      cacheWriteLong = j['cache_write_long'] as int?,
      input = j['input'] as int?,
      cacheRead = j['cache_read'] as int?,
      cacheWrite = j['cache_write'] as int?,
      output = j['output'] as int?,
      reasoning = j['reasoning'] as int?,
      context = (j['context'] as num?)?.toDouble();
  final int? input, cacheRead, cacheWrite, output, reasoning;

  /// The whole prompt; of what was written to a cache, what is kept for an hour.
  final int? prompt, cacheWriteLong;
  final double? context;
}

/// What was used, as it was then.
class UsedOn {
  UsedOn.decode(Json j)
    : harness = j['harness']! as String,
      lane = _enum(Lane.values, j['lane'], Lane.unknown),
      provider = j['provider'] as String?,
      connection = j['connection'] as String?,
      model = j['model'] as String?,
      answered = j['answered'] as String?,
      speed = j['speed'] as String?;
  final String harness;
  final Lane lane;

  /// [model] was asked for, [answered] is said to have answered.
  final String? provider, connection, model, answered, speed;
}

class Cost {
  Cost.decode(Json j)
    : amount = (j['amount']! as num).toDouble(),
      currency = j['currency']! as String,
      provenance = _enum(Known.values, j['provenance'], Known.unknown),
      of = _enum(Covers.values, j['of'], Covers.unknown);
  final double amount;
  final String currency;
  final Known provenance;
  final Covers of;
}

/// One model's part of everything so far; of no model, all of it.
class ModelTotal {
  ModelTotal.decode(Json j)
    : model = j['model'] as String?,
      usage = Usage.decode(j['usage']! as Json),
      cost = j['cost'] == null ? null : Cost.decode(j['cost']! as Json);
  final String? model;
  final Usage usage;
  final Cost? cost;
}

sealed class Body {
  const Body();

  /// A body this build does not know, or one that does not decode, becomes [UnknownBody].
  static Body decode(Json j) {
    final type = j['type'];
    try {
      return switch (type) {
        'session.created' => SessionCreated(j['title']! as String, j['workspace'] as String?),
        'session.titled' => SessionTitled(j['title']! as String),
        'agent.added' => AgentAdded(
          j['agent']! as String,
          j['name']! as String,
          Execution.decode(j['execution']! as Json),
          j['parent'] as String?,
          access: j['access'] == null ? null : _enum(Access.values, j['access'], Access.unknown),
          apart: j['apart'] as bool? ?? false,
          from: switch (j['from']) {
            final Json f => Branched(
              f['agent']! as String,
              f['item']! as String,
              kept: f['with'] as bool? ?? false,
            ),
            _ => null,
          },
        ),
        'agent.changed' => AgentChanged(
          j['agent']! as String,
          Execution.decode(j['execution']! as Json),
          j['access'] == null ? null : _enum(Access.values, j['access'], Access.unknown),
        ),
        'agent.state' => AgentStateChanged(
          j['agent']! as String,
          _enum(AgentPhase.values, j['state'], AgentPhase.unknown),
        ),
        'run.started' => RunStarted(
          j['run']! as String,
          j['agent']! as String,
          why: Why.decode(j['why']),
        ),
        'run.stopping' => RunStopping(j['run']! as String),
        'run.ended' => RunEnded(
          j['run']! as String,
          _enum(Outcome.values, j['outcome'], Outcome.unknown),
          j['error'] as String?,
          limit: j['limit'] == null ? null : LimitStop.decode(j['limit']! as Json),
        ),
        'item.started' => ItemStarted(
          j['item']! as String,
          j['run']! as String,
          j['agent']! as String,
          _enum(ItemKind.values, j['kind'], ItemKind.unknown),
          j['name'] as String? ?? '',
          j['args'],
          argsCut: j['args_cut'] as int? ?? 0,
          key: j['key'] as String?,
          attached: Attached.all(j['with']),
        ),
        'item.delta' => ItemDelta(j['item']! as String, j['text']! as String),
        'item.ended' => ItemEnded(
          j['item']! as String,
          _enum(Outcome.values, j['outcome'], Outcome.unknown),
          j['text']! as String,
          j['result'],
          resultCut: j['result_cut'] as int? ?? 0,
        ),
        'request.opened' => RequestOpened(
          j['request']! as String,
          j['agent']! as String,
          j['what']! as String,
          j['subject']! as String,
          j['scope']! as String,
          _enum(Answerable.values, j['answerable'], Answerable.unknown),
          digest: j['digest'] as String? ?? '',
          item: j['item'] as String?,
          session: j['session'] as bool? ?? false,
        ),
        'request.closed' => RequestClosed(j['request']! as String, j['answer']! as String),
        'question.opened' => QuestionOpened(
          j['question']! as String,
          j['agent']! as String,
          [for (final a in j['asks']! as List<Object?>) Ask.decode(a! as Json)],
          digest: j['digest'] as String? ?? '',
          run: j['run'] as String?,
        ),
        'question.closed' => QuestionClosed(
          j['question']! as String,
          _enum(Put.values, j['how'], Put.unknown),
          [for (final p in j['said'] as List<Object?>? ?? const []) Pick.decode(p! as Json)],
        ),
        'usage' => UsageReported(
          j['agent']! as String,
          Usage.decode(j['usage']! as Json),
          _enum(Known.values, j['provenance'], Known.unknown),
          of: _enum(Covers.values, j['of'], Covers.unknown),
          run: j['run'] as String?,
          on: j['on'] == null ? null : UsedOn.decode(j['on']! as Json),
          cost: j['cost'] == null ? null : Cost.decode(j['cost']! as Json),
          totals: [
            for (final t in (j['totals'] as List<Object?>?) ?? const [])
              ModelTotal.decode(t! as Json),
          ],
          cut: j['cut'] as bool? ?? false,
          aside: j['aside'] as bool? ?? false,
        ),
        'agent.context' => AgentContext(
          j['agent']! as String,
          j['used'] as int?,
          j['window'] as int?,
          _enum(Known.values, j['provenance'], Known.unknown),
        ),
        'todo' => TodoSaid(
          j['agent']! as String,
          [for (final s in (j['steps'] as List<Object?>?) ?? const []) Todo.decode(s! as Json)],
          run: j['run'] as String?,
          text: j['text'] as String?,
        ),
        'session.brought' => SessionBrought(BroughtIn.decode(j)),
        'prompt.waits' => PromptWaits._decode(j),
        'prompt.heard' => PromptHeard._decode(j),
        'prompt.taken' => PromptTaken._decode(j),
        'agent.hears' => AgentHears._decode(j),
        _ => UnknownBody('$type'),
      };
    } on TypeError {
      return UnknownBody('$type');
    }
  }

  static const types = {
    'session.created',
    'session.titled',
    'agent.added',
    'agent.changed',
    'agent.state',
    'run.started',
    'run.stopping',
    'run.ended',
    'item.started',
    'item.delta',
    'item.ended',
    'request.opened',
    'request.closed',
    'question.opened',
    'question.closed',
    'usage',
    'agent.context',
    'todo',
    'session.brought',
    'prompt.waits',
    'prompt.heard',
    'prompt.taken',
    'agent.hears',
  };
}

class SessionCreated extends Body {
  const SessionCreated(this.title, this.workspace);
  final String title;
  final String? workspace;
}

class SessionTitled extends Body {
  const SessionTitled(this.title);
  final String title;
}

/// Where a branch of Axiom's own loop began, in sessions of before decision 0023: with another's
/// items up to one, which is [kept] with them or not.
class Branched {
  const Branched(this.agent, this.item, {this.kept = false});
  final String agent, item;
  final bool kept;
}

class AgentAdded extends Body {
  const AgentAdded(
    this.agent,
    this.name,
    this.execution,
    this.parent, {
    this.access,
    this.apart = false,
    this.from,
  });

  /// It works in a copy of the folder of its own.
  final bool apart;

  /// It goes on from another's conversation.
  final Branched? from;
  final String agent, name;
  final Execution execution;
  final String? parent;
  final Access? access;
}

/// What it runs on or may do is another from here on.
class AgentChanged extends Body {
  const AgentChanged(this.agent, this.execution, this.access);
  final String agent;
  final Execution execution;
  final Access? access;
}

class AgentStateChanged extends Body {
  const AgentStateChanged(this.agent, this.state);
  final String agent;
  final AgentPhase state;
}

class RunStarted extends Body {
  const RunStarted(this.run, this.agent, {this.why});
  final String run, agent;

  /// Null: something was said to it.
  final Why? why;
}

/// Its person has asked for it to stop. How it ends is said when it has.
class RunStopping extends Body {
  const RunStopping(this.run);
  final String run;
}

class RunEnded extends Body {
  const RunEnded(this.run, this.outcome, this.error, {this.limit});
  final String run;
  final Outcome outcome;
  final String? error;

  /// It failed because what it runs on is spent.
  final LimitStop? limit;
}

class ItemStarted extends Body {
  const ItemStarted(
    this.item,
    this.run,
    this.agent,
    this.kind,
    this.name,
    this.args, {
    this.argsCut = 0,
    this.key,
    this.attached = const [],
  });

  /// Of what a person said: what they gave with it.
  final List<Attached> attached;

  /// Of what a person said: the name their client gave it.
  final String? key;

  /// How many bytes of arguments were too many to keep; then there are none.
  final int argsCut;
  final String item, run, agent, name;
  final ItemKind kind;
  final Object? args;
}

class ItemDelta extends Body {
  const ItemDelta(this.item, this.text);
  final String item, text;
}

class ItemEnded extends Body {
  const ItemEnded(this.item, this.outcome, this.text, this.result, {this.resultCut = 0});
  final int resultCut;
  final String item, text;
  final Outcome outcome;
  final Object? result;
}

class RequestOpened extends Body {
  const RequestOpened(
    this.request,
    this.agent,
    this.what,
    this.subject,
    this.scope,
    this.answerable, {
    this.digest = '',
    this.item,
    this.session = false,
  });
  final String request, agent, what, subject, scope;
  final Answerable answerable;

  /// Names exactly this question; sent back with the answer (SI-2).
  final String digest;

  /// The tool call it is about.
  final String? item;

  /// Whether it can be allowed for the rest of the session.
  final bool session;
}

class RequestClosed extends Body {
  const RequestClosed(this.request, this.answer);
  final String request, answer;
}

class UsageReported extends Body {
  const UsageReported(
    this.agent,
    this.usage,
    this.provenance, {
    this.of = Covers.unknown,
    this.run,
    this.on,
    this.cost,
    this.totals = const [],
    this.cut = false,
    this.aside = false,
  });
  final String agent;
  final Usage usage;
  final Known provenance;

  /// What [usage] covers.
  final Covers of;
  final String? run;
  final UsedOn? on;
  final Cost? cost;
  final List<ModelTotal> totals;

  /// The answer broke off: there may have been more.
  final bool cut;

  /// Not for the conversation itself, but to summarise it.
  final bool aside;
}

/// How full an agent's context is, in tokens, in place of what was said before.
class AgentContext extends Body {
  const AgentContext(this.agent, this.used, this.window, this.provenance);
  final String agent;

  /// Null: not known any more. [window] is null until it is known.
  final int? used, window;
  final Known provenance;
}

enum TodoState { todo, doing, done, unknown }

/// One of the things an agent means to do.
class Todo {
  const Todo(this.text, this.state);
  Todo.decode(Json j)
    : text = j['text']! as String,
      state = _enum(TodoState.values, j['state'], TodoState.unknown);
  final String text;
  final TodoState state;
}

/// What an agent means to do, as it says itself: all of it, in place of what it said before.
class TodoSaid extends Body {
  const TodoSaid(this.agent, this.steps, {this.run, this.text});
  final String agent;
  final List<Todo> steps;
  final String? run;

  /// Markdown.
  final String? text;
}

/// The beginning of the session is from elsewhere (decision 0026).
class SessionBrought extends Body {
  const SessionBrought(this.from);
  final BroughtIn from;
}

class UnknownBody extends Body {
  const UnknownBody(this.type);
  final String type;
}

class Event {
  const Event(this.seq, this.at, this.body);
  Event.decode(Json j)
    : seq = j['seq']! as int,
      at = j['at']! as int,
      body = Body.decode(j['body']! as Json);
  final int seq, at;
  final Body body;
}

class SessionInfo {
  SessionInfo.decode(Json j)
    : id = j['id']! as String,
      title = j['title']! as String,
      workspace = j['workspace'] as String?,
      created = j['created']! as int,
      updated = j['updated']! as int,
      lastSeq = j['last_seq']! as int,
      running = j['running']! as bool,
      arranged = Arranged.decode(j);
  final String id, title;
  final String? workspace;
  final int created, updated, lastSeq;
  final bool running;
  final Arranged arranged;
}

sealed class Message {
  const Message();
  static Message decode(Json j) {
    if (j case {'session': final String s, 'events': final List<Object?> e}) {
      return Events(s, [for (final x in e) Event.decode(x! as Json)]);
    }
    if (j case {'session': final String s, 'resync': final int n}) return Resync(s, n);
    if (j case {'session': final String s, 'fault': final String f}) return Fault(s, f);
    if (j case {'waiting': final int n}) return WaitingChanged(n);
    if (j case {'open': final String path}) {
      final f = j['filled'] as Json?;
      return FolderOpened(path, f == null ? null : Filled.decode(f));
    }
    if (j case {'limits': final int n}) return LimitsChanged(n);
    if (j case {'sessions': final int n}) return SessionsChanged(n);
    if (j case {'id': final int id, 'error': final Json e}) {
      return Failed(id, e['code'] as String? ?? 'unknown', e['message'] as String? ?? '');
    }
    if (j case {'id': final int id}) return Answered(id, j['result']);
    throw FormatException('not a message', j);
  }
}

class Events extends Message {
  const Events(this.session, this.events);
  final String session;
  final List<Event> events;
}

/// What waits for a person is something else now.
/// A person asked in a terminal for a folder to be shown.
class FolderOpened extends Message {
  const FolderOpened(this.path, [this.filled]);
  final String path;

  /// Words for the box there.
  final Filled? filled;
}

class WaitingChanged extends Message {
  const WaitingChanged(this.count);
  final int count;
}

/// What is known of accounts' plans is something else now.
class LimitsChanged extends Message {
  const LimitsChanged(this.count);
  final int count;
}

/// The list of sessions is another now.
class SessionsChanged extends Message {
  const SessionsChanged(this.count);
  final int count;
}

class Resync extends Message {
  const Resync(this.session, this.last);
  final String session;
  final int last;
}

/// The host cannot read or write this session. Nothing more comes for it.
class Fault extends Message {
  const Fault(this.session, this.words);
  final String session, words;
}

class Answered extends Message {
  const Answered(this.id, this.result);
  final int id;
  final Object? result;
}

class Failed extends Message implements Exception {
  const Failed(this.id, this.code, this.message);
  final int id;
  final String code, message;
  @override
  String toString() => message;
}
