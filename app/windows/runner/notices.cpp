#include "notices.h"

#include <flutter/standard_method_codec.h>

#include <string>

namespace {

// Small numbers come in 32 bits, and others in 64.
bool NumberOf(const flutter::EncodableValue* v, int64_t* out) {
  if (v == nullptr) {
    return false;
  }
  if (const auto* n = std::get_if<int32_t>(v)) {
    *out = *n;
    return true;
  }
  if (const auto* n = std::get_if<int64_t>(v)) {
    *out = *n;
    return true;
  }
  return false;
}

}  // namespace

Notices::Notices(HWND window, flutter::BinaryMessenger* messenger)
    : window_(window),
      channel_(std::make_unique<flutter::MethodChannel<flutter::EncodableValue>>(
          messenger, "axiom/told",
          &flutter::StandardMethodCodec::GetInstance())) {
  channel_->SetMethodCallHandler(
      [this](const flutter::MethodCall<flutter::EncodableValue>& call,
             std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>>
                 result) {
        const std::string& what = call.method_name();
        int64_t id = 0;
        if (what == "allowed" || what == "ask") {
          result->Success(flutter::EncodableValue(std::string("flashes")));
          return;
        }
        if (what == "show") {
          const auto* args =
              std::get_if<flutter::EncodableMap>(call.arguments());
          if (args != nullptr) {
            const auto at = args->find(flutter::EncodableValue("id"));
            if (at != args->end() && NumberOf(&at->second, &id)) {
              told_.insert(id);
              // Until its person comes to the window.
              Flash(FLASHW_TRAY | FLASHW_TIMERNOFG);
            }
          }
        } else if (what == "withdraw") {
          if (NumberOf(call.arguments(), &id) && told_.erase(id) > 0 &&
              told_.empty()) {
            Flash(FLASHW_STOP);
          }
        }
        result->Success();
      });
}

Notices::~Notices() {
  channel_->SetMethodCallHandler(nullptr);
}

void Notices::Flash(DWORD how) {
  FLASHWINFO info = {sizeof(FLASHWINFO), window_, how, 0, 0};
  ::FlashWindowEx(&info);
}
