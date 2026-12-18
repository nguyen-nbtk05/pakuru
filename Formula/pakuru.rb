class Pakuru < Formula
  desc "Terminal video & audio downloader built on yt-dlp"
  homepage "https://github.com/nguyen-nbtk05/pakuru"
  version "0.3.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/nguyen-nbtk05/pakuru/releases/download/v0.3.0/pakuru-v0.3.0-aarch64-apple-darwin.tar.gz"
      sha256 "f0d97836ee617fe82e27a59ec87eab21cb89d30d1ae573611b35ae1e1e18d899"
    end
    on_intel do
      url "https://github.com/nguyen-nbtk05/pakuru/releases/download/v0.3.0/pakuru-v0.3.0-x86_64-apple-darwin.tar.gz"
      sha256 "0ad24814778374fcb266208927cdda593bb55fb265d1b8e0ec42c019a366131f"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/nguyen-nbtk05/pakuru/releases/download/v0.3.0/pakuru-v0.3.0-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "d6bdbcee2f5619699d5ba8379e0e65341c752870bf755cb9a7cfc2006d8f27a6"
    end
    on_intel do
      url "https://github.com/nguyen-nbtk05/pakuru/releases/download/v0.3.0/pakuru-v0.3.0-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "d39764b2d7b9422824a33296349ee33d65d83eab690cf7972913e6e65a6b5962"
    end
  end

  def install
    bin.install "pakuru"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/pakuru --version")
  end
end
