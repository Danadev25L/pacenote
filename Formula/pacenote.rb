# Written by ship/pack.mjs. To install: brew tap Danadev25L/pacenote https://github.com/Danadev25L/pacenote && brew install Danadev25L/pacenote/pacenote
# (the short name alone is not enough, because Homebrew wants to know that you trust this place)
class Pacenote < Formula
  desc "Lets an AI use websites for you and remembers the way"
  homepage "https://github.com/Danadev25L/pacenote"
  version "2.0.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/Danadev25L/pacenote/releases/download/v2.0.0/pacenote-2.0.0-aarch64-apple-darwin.tar.gz"
      sha256 "1398c7847e14f0990ca82ed386d455bc1f9a0e509612424fcb929d2486f4ce93"
    end
    on_intel do
      url "https://github.com/Danadev25L/pacenote/releases/download/v2.0.0/pacenote-2.0.0-x86_64-apple-darwin.tar.gz"
      sha256 "48bdef831503a147aaa64d4e9ac1b275f4606f955f2044aace733256d779f38c"
    end
  end
  on_linux do
    on_arm do
      url "https://github.com/Danadev25L/pacenote/releases/download/v2.0.0/pacenote-2.0.0-aarch64-unknown-linux-musl.tar.gz"
      sha256 "91d2abfd837829b5e18b8000c3b11647f4edb9d975252874824890f3860254c7"
    end
    on_intel do
      url "https://github.com/Danadev25L/pacenote/releases/download/v2.0.0/pacenote-2.0.0-x86_64-unknown-linux-musl.tar.gz"
      sha256 "d4a3a39ef497c6866342b6338851aa879e55f0281e3a945ca6c4b656a80e9b7b"
    end
  end

  def install
    bin.install "pacenote"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/pacenote --version")
  end
end
