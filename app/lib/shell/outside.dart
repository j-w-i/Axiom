import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart';

/// How a person is shown the system's own window for a folder. Tests take its place: they open none.
@visibleForTesting
Future<String?> Function(String? at) folders = (at) =>
    getDirectoryPath(initialDirectory: at, confirmButtonText: 'Choose');

/// The same for a file.
@visibleForTesting
Future<String?> Function(String? at) files = (at) async =>
    (await openFile(initialDirectory: at, confirmButtonText: 'Choose'))?.path;

/// The same for files that are to be attached, as many as are wanted.
@visibleForTesting
Future<List<String>> Function() several = () async => [
  for (final f in await openFiles(confirmButtonText: 'Attach')) f.path,
];

/// The files a person chose. Only because they pressed something that says so.
Future<List<String>> chooseFiles() async {
  try {
    return await several();
  } on Object {
    return const [];
  }
}

/// The file a person chose, or null. Only because they pressed something that says so.
Future<String?> chooseFile(String at) async {
  try {
    final cut = at.lastIndexOf(RegExp(r'[/\\]'));
    return await files(cut > 0 ? at.substring(0, cut) : null);
  } on Object {
    return null;
  }
}

/// The folder a person chose, or null. Only because they pressed something that says so.
Future<String?> chooseFolder(String at) async {
  try {
    return await folders(at.isEmpty ? null : at);
  } on Object {
    return null;
  }
}
