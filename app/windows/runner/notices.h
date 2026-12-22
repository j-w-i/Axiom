#ifndef RUNNER_NOTICES_H_
#define RUNNER_NOTICES_H_

#include <flutter/binary_messenger.h>
#include <flutter/encodable_value.h>
#include <flutter/method_channel.h>
#include <windows.h>

#include <memory>
#include <set>

// Tells a person of what waits for them, outside the window
// (app/lib/shell/told.dart). A notification needs a name and a shortcut that only
// an installer makes, so here the taskbar flashes, and Settings says so.
class Notices {
 public:
  Notices(HWND window, flutter::BinaryMessenger* messenger);
  ~Notices();
  Notices(const Notices&) = delete;
  Notices& operator=(const Notices&) = delete;

 private:
  void Flash(DWORD how);

  HWND window_;
  std::unique_ptr<flutter::MethodChannel<flutter::EncodableValue>> channel_;
  // What is told and has not been taken back.
  std::set<int64_t> told_;
};

#endif  // RUNNER_NOTICES_H_
