import 'dart:convert';
import 'dart:ffi' show DynamicLibrary, DynamicLibraryExtension, Uint32;
import 'dart:io';
import 'dart:isolate';

/// What was being written to one agent, as it is kept; or to nobody yet, in the page a new session
/// begins on ([Kept.start]).
class Kept {
  const Kept(this.session, this.agent, this.text, this.at, {this.said, this.key, this.away = false})
    : folder = '';
  const Kept.start(this.text, this.folder, this.at)
    : session = '',
      agent = '',
      said = null,
      key = null,
      away = false;
  final String session, agent, text;

  /// Where the new session is to work.
  final String folder;

  /// When it was written, in milliseconds: of two windows' the later counts.
  final int at;

  /// What was sent and nobody has answered, and the name it has: sent again, it is heard once.
  final String? said, key;

  /// It was on its way when this was written, and is not in [text].
  final bool away;

  (String, String) get id => (session, agent);
  bool get isStart => session.isEmpty;
  bool get empty => text.trim().isEmpty && said == null;

  Map<String, Object> encode() => {
    if (!isStart) ...{'session': session, 'agent': agent},
    'text': text,
    'at': at,
    if (folder.isNotEmpty) 'folder': folder,
    'said': ?said,
    'key': ?key,
    if (away) 'away': true,
  };

  static Kept decode(Map<String, Object?> j, {bool start = false}) {
    final text = j['text']! as String, at = j['at']! as int;
    if (start) return Kept.start(text, j['folder'] as String? ?? '', at);
    return Kept(
      j['session']! as String,
      j['agent']! as String,
      text,
      at,
      said: j['said'] as String?,
      key: j['key'] as String?,
      away: j['away'] as bool? ?? false,
    );
  }

  /// Its words, in bytes.
  int get size => utf8.encode(text).length + (said == null ? 0 : utf8.encode(said!).length);
}

typedef KeptDrafts = Map<(String, String), Kept>;

/// Where what a person is writing is kept until it is sent: beside what they chose of the window,
/// for them alone, and nowhere else. It is said to nobody: the host does not read it, it is in no log
/// and in no journal, and no agent can read the folder it is in (SI-12). It may well hold a key that
/// was pasted.
class DraftsFile {
  const DraftsFile(this.path);
  final String path;

  /// Bytes of one, of all together; how many, and for how long.
  static const each = 64 * 1024, all = 2 * 1024 * 1024, count = 256;
  static const age = Duration(days: 30);

  /// Larger is not what was written here: everything in it may be written with escapes.
  static const _most = 8 * all;

  /// What is there. Any fault in it means none; the file is put aside then, not thrown away.
  KeptDrafts read() {
    final f = File(path);
    try {
      if (!f.existsSync()) return {};
      if (f.lengthSync() > _most) throw const FormatException('too large');
      final j = jsonDecode(f.readAsStringSync()) as Map<String, Object?>;
      if (j['v'] != 1) throw const FormatException('of another version');
      return {
        for (final d in j['all']! as List)
          if (Kept.decode(d as Map<String, Object?>) case final k when !k.isStart) k.id: k,
        if (j['start'] case final Map<String, Object?> s) ('', ''): Kept.decode(s, start: true),
      };
    } on Object {
      try {
        f.renameSync('$path.bad');
      } on FileSystemException {
        // It is as it was, and is not read.
      }
      return {};
    }
  }

  /// Puts [changed] in the place of what is there, where that is not newer; empty ones go. Whole or
  /// not at all, and one window after another.
  void put(List<Kept> changed, {DateTime? now}) {
    if (changed.isEmpty) return;
    RandomAccessFile? lock;
    try {
      Directory(File(path).parent.path).createSync(recursive: true);
      lock = _own('$path.lock').openSync(mode: FileMode.append);
      try {
        lock.lockSync(FileLock.blockingExclusive);
      } on FileSystemException {
        // Where files cannot be locked, two windows that write in the same moment are two.
      }
      final have = read();
      for (final k in changed) {
        if ((have[k.id]?.at ?? 0) > k.at) continue;
        // A part of one would be taken for all of it.
        if (k.empty || k.size > each) {
          have.remove(k.id);
        } else {
          have[k.id] = k;
        }
      }
      final keep = _fits(have, now ?? DateTime.now());
      if (keep.isEmpty) {
        if (File(path).existsSync()) File(path).deleteSync();
        return;
      }
      final next = File('$path.new');
      // One that a crash left may be anybody's: it is not written into.
      if (FileSystemEntity.typeSync(next.path, followLinks: false) !=
          FileSystemEntityType.notFound) {
        next.deleteSync();
      }
      _own(next.path).writeAsStringSync(
        jsonEncode({
          'v': 1,
          'all': [
            for (final k in keep)
              if (!k.isStart) k.encode(),
          ],
          'start': ?keep.where((k) => k.isStart).firstOrNull?.encode(),
        }),
        flush: true,
      );
      next.renameSync(path);
    } on FileSystemException catch (e) {
      // Its words are not in it.
      stderr.writeln('axiom: what is being written is not kept: ${e.message}');
    } finally {
      lock?.closeSync();
    }
  }

  /// Not on the isolate that draws.
  Future<void> putLater(List<Kept> changed) {
    final f = DraftsFile(path);
    try {
      _writing.createSync(recursive: true);
    } on FileSystemException {
      // Then it cannot be written either, and says so.
    }
    return Isolate.run(() {
      try {
        f.put(changed);
      } finally {
        try {
          f._writing.deleteSync();
        } on FileSystemException {
          // It was not made.
        }
      }
    });
  }

  /// There while [putLater] is at it: empty. The lock holds other processes back, and not the other
  /// isolates of this one.
  File get _writing => File('$path.$pid');

  /// Waits without going on with anything until [putLater] is done; false if that is too long.
  bool waitForLater() {
    final since = Stopwatch()..start();
    while (_writing.existsSync()) {
      if (since.elapsed > const Duration(seconds: 2)) return false;
      sleep(const Duration(milliseconds: 1));
    }
    return true;
  }

  /// The newest that fit.
  static List<Kept> _fits(KeptDrafts have, DateTime now) {
    final since = now.subtract(age).millisecondsSinceEpoch;
    final newest = have.values.where((k) => k.at >= since).toList()
      ..sort((a, b) => b.at.compareTo(a.at));
    var left = all;
    return [
      for (final k in newest.take(count))
        if ((left -= k.size) >= 0) k,
    ];
  }

  /// Nothing of it stays.
  void remove() {
    for (final p in [path, '$path.bad', '$path.new', '$path.lock']) {
      try {
        if (File(p).existsSync()) File(p).deleteSync();
      } on FileSystemException catch (e) {
        stderr.writeln('axiom: what was being written is still there: ${e.message}');
      }
    }
  }

  /// Makes the file, if it is not there, for its owner alone. Dart has no word for that: what the
  /// system takes away from every new file is said for this one. On Windows the folder is the
  /// person's own.
  static File _own(String path) {
    final f = File(path);
    if (f.existsSync()) return f;
    if (Platform.isWindows) return f..createSync();
    final umask = DynamicLibrary.process()
        .lookupFunction<Uint32 Function(Uint32), int Function(int)>('umask');
    final was = umask(0x3f);
    try {
      f.createSync(exclusive: true);
    } finally {
      umask(was & 0x1ff);
    }
    return f;
  }
}
