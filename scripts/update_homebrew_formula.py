#!/usr/bin/env python3
"""Print the Homebrew formula for a published GitHub release."""

import sys


def main() -> int:
    if len(sys.argv) not in (4, 5):
        print(
            "usage: update_homebrew_formula.py VERSION MACOS_ARM64_SHA256 LINUX_X86_64_SHA256 [REPO]",
            file=sys.stderr,
        )
        return 2
    version = sys.argv[1]
    macos_sha = sys.argv[2]
    linux_sha = sys.argv[3]
    repo = sys.argv[4] if len(sys.argv) == 5 else "leni8ec/token-trigger"
    base = f"https://github.com/{repo}/releases/download/v{version}"
    macos_url = f"{base}/token-trigger-v{version}-aarch64-apple-darwin.tar.gz"
    linux_url = f"{base}/token-trigger-v{version}-x86_64-unknown-linux-gnu.tar.gz"
    print(
        f"""class TokenTrigger < Formula
  desc "Start subscription usage windows for AI coding agents"
  homepage "https://github.com/{repo}"
  version "{version}"
  license "MIT"

  on_macos do
    on_arm do
      url "{macos_url}"
      sha256 "{macos_sha}"
    end
  end

  on_linux do
    on_intel do
      url "{linux_url}"
      sha256 "{linux_sha}"
    end
  end

  def install
    bin.install Dir["**/token-trigger"].find {{ |path| File.file?(path) }}
    bin.install Dir["**/tt"].find {{ |path| File.file?(path) }}
    doc.install Dir["**/README.md"].find {{ |path| File.file?(path) }}
    doc.install Dir["**/LICENSE"].find {{ |path| File.file?(path) }}
  end

  test do
    assert_match "token-trigger", shell_output("#{{bin}}/tt --version")
  end
end"""
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
