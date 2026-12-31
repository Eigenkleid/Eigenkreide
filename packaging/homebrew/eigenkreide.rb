# SPDX-License-Identifier: MPL-2.0
class Eigenkreide < Formula
  desc "Numerical computing with matrices, at a prompt (ek) and with graphics (ekg)"
  homepage "https://github.com/Eigenkleid/Eigenkreide"
  license "MPL-2.0"
  # A version needs: url "<this address>", tag: "<version>", revision: "<commit>"
  head "https://github.com/Eigenkleid/Eigenkreide.git", branch: "main"

  depends_on "cmake" => :build
  # The static library becomes a part of the programs, which read MAT-files of version 7.3 with it.
  depends_on "hdf5" => :build
  depends_on "rust" => :build

  on_linux do
    depends_on "fontconfig"
    depends_on "libx11"
    depends_on "libxcursor"
    depends_on "libxi"
    depends_on "libxkbcommon"
    depends_on "vulkan-loader"
    depends_on "wayland"
    depends_on "zlib-ng-compat"
  end

  deny_network_access!

  def fetch
    system "make", "fetch"
  end

  def install
    # Without this line, Homebrew compiles for a small size, not for speed.
    ENV["HOMEBREW_OPTIMIZATION_LEVEL"] = "O3"
    if OS.mac?
      system "make", "app", "OFFLINE=1"
      app = prefix/"EigenKreide.app"
      prefix.install "target/dist/EigenKreide.app"
      bin.install_symlink app/"Contents/Resources/bin/eigenkleid"
      bin.install_symlink app/"Contents/Resources/bin/eigenkleid" => "ek"
      # A script, because macOS does not see the application behind a link, and then not its name and permissions.
      bin.write_exec_script app/"Contents/MacOS/eigenkreide"
      bin.install_symlink "eigenkreide" => "ekg"
    else
      system "make", "install", "OFFLINE=1", "PREFIX=#{prefix}"
    end
  end

  def caveats
    on_macos do
      <<~EOS
        The application is in
          #{opt_prefix}/EigenKreide.app
        To show it in the folder "Applications", make a link:
          ln -s #{opt_prefix}/EigenKreide.app /Applications/EigenKreide.app
      EOS
    end
  end

  test do
    assert_equal "2", shell_output("#{bin}/ek -e 'disp(1+1)'").strip
    assert_match "usage: eigenkreide", shell_output("#{bin}/ekg --help")
    system "codesign", "--verify", "--deep", "--strict", prefix/"EigenKreide.app" if OS.mac?
  end
end
