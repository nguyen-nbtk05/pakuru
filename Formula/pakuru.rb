class Pakuru < Formula
  desc "Terminal video & audio downloader built on yt-dlp"
  homepage "https://github.com/nguyen-nbtk05/pakuru"
  version "0.4.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/nguyen-nbtk05/pakuru/releases/download/v0.4.0/pakuru-v0.4.0-aarch64-apple-darwin.tar.gz"
      sha256 "5e4758ae44adc4e81f2a9eaf6006e5df346bcd10c23707f68fd39af533e35acd"
    end
    on_intel do
      url "https://github.com/nguyen-nbtk05/pakuru/releases/download/v0.4.0/pakuru-v0.4.0-x86_64-apple-darwin.tar.gz"
      sha256 "4fe174ab4b1b993c3f55040fda84792fbbbccf126ab9ba1ecbef100fed8d505f"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/nguyen-nbtk05/pakuru/releases/download/v0.4.0/pakuru-v0.4.0-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "1982d35eb25daaf28345fa673b289a54e3386bfebb22313021a2dfbfadd59a12"
    end
    on_intel do
      url "https://github.com/nguyen-nbtk05/pakuru/releases/download/v0.4.0/pakuru-v0.4.0-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "1248d41ddf74486b9e0bbd76a288b96086d62cce9b5e5ffdb35a7b5ba61728be"
    end
  end

  def install
    bin.install "pakuru"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/pakuru --version")
  end
end
