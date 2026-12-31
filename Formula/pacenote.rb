# Written by ship/pack.mjs. To install: brew tap Danadev25L/pacenote https://github.com/Danadev25L/pacenote && brew install Danadev25L/pacenote/pacenote
# (the short name alone is not enough, because Homebrew wants to know that you trust this place)
class Pacenote < Formula
  desc "Lets an AI use websites for you and remembers the way"
  homepage "https://github.com/Danadev25L/pacenote"
  version "2.0.1"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/Danadev25L/pacenote/releases/download/v2.0.1/pacenote-2.0.1-aarch64-apple-darwin.tar.gz"
      sha256 "3ce8330f9d15c50637b7e95f192c552786c15ec9faa42f769088ee3b4b75c943"
    end
    on_intel do
      url "https://github.com/Danadev25L/pacenote/releases/download/v2.0.1/pacenote-2.0.1-x86_64-apple-darwin.tar.gz"
      sha256 "1d40fd297d2acb8cf3627664df0e77d6e45e784ff551a0c59a15e953902bfc1b"
    end
  end
  on_linux do
    on_arm do
      url "https://github.com/Danadev25L/pacenote/releases/download/v2.0.1/pacenote-2.0.1-aarch64-unknown-linux-musl.tar.gz"
      sha256 "4d0ba387aeb6b0d9b6bc83b418931e8caaa794420dfef8c3cdc9628006e40625"
    end
    on_intel do
      url "https://github.com/Danadev25L/pacenote/releases/download/v2.0.1/pacenote-2.0.1-x86_64-unknown-linux-musl.tar.gz"
      sha256 "eb750b1ea2845d23daabaacc6454d5b8de664a0d58ea876fcf36cadce03288d7"
    end
  end

  def install
    bin.install "pacenote"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/pacenote --version")
  end
end
