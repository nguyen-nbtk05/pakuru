class Pakuru < Formula
  desc "Terminal video & audio downloader built on yt-dlp"
  homepage "https://github.com/nguyen-nbtk05/pakuru"
  version "0.3.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/nguyen-nbtk05/pakuru/releases/download/v0.3.0/pakuru-v0.3.0-aarch64-apple-darwin.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    end
    on_intel do
      url "https://github.com/nguyen-nbtk05/pakuru/releases/download/v0.3.0/pakuru-v0.3.0-x86_64-apple-darwin.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/nguyen-nbtk05/pakuru/releases/download/v0.3.0/pakuru-v0.3.0-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    end
    on_intel do
      url "https://github.com/nguyen-nbtk05/pakuru/releases/download/v0.3.0/pakuru-v0.3.0-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    end
  end

  def install
    bin.install "pakuru"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/pakuru --version")
  end
end
