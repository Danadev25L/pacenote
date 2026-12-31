# Written by ship/pack.mjs. To install: brew tap Danadev25L/pacenote https://github.com/Danadev25L/pacenote && brew install Danadev25L/pacenote/pacenote
# (the short name alone is not enough, because Homebrew wants to know that you trust this place)
class Pacenote < Formula
  desc "Lets an AI use websites for you and remembers the way"
  homepage "https://github.com/Danadev25L/pacenote"
  version "2.0.2"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/Danadev25L/pacenote/releases/download/v2.0.2/pacenote-2.0.2-aarch64-apple-darwin.tar.gz"
      sha256 "97d178789521ab87c07acd9367cc7a3bd753a51a7eb52cb4ad8b07b88b40b4fd"
    end
    on_intel do
      url "https://github.com/Danadev25L/pacenote/releases/download/v2.0.2/pacenote-2.0.2-x86_64-apple-darwin.tar.gz"
      sha256 "904fc73043cbcf00d2a1a9a0ddf6a1ab1836d0759d93e76f7f33715faf92fc35"
    end
  end
  on_linux do
    on_arm do
      url "https://github.com/Danadev25L/pacenote/releases/download/v2.0.2/pacenote-2.0.2-aarch64-unknown-linux-musl.tar.gz"
      sha256 "2dce51cb8d68652ab1cda60be19025c96b3e559e0b51b9d58ca63637b65dcf9b"
    end
    on_intel do
      url "https://github.com/Danadev25L/pacenote/releases/download/v2.0.2/pacenote-2.0.2-x86_64-unknown-linux-musl.tar.gz"
      sha256 "ca5d7488658d44004a22e1c82cf55bea68ba4fd9b4848a7c131e4ef8a939e555"
    end
  end

  def install
    bin.install "pacenote"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/pacenote --version")
  end
end
