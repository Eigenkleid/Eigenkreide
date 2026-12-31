# SPDX-License-Identifier: MPL-2.0
class Eigenkreide < Formula
  desc "Numerical computing with matrices, at a prompt (ek) and with graphics (ekg)"
  homepage "https://github.com/Eigenkleid/Eigenkreide"
  license "MPL-2.0"
  head "ssh://git@github.com/Eigenkleid/Eigenkreide.git", branch: "main"

  depends_on "cmake" => :build
  # The static library becomes a part of the programs, which read MAT-files of version 7.3 with it.
  depends_on "hdf5" => :build
  depends_on "rust" => :build
  depends_on "pcre2"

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

  # The versions that Eigenkleid pins; release.py writes this part. Eigen 5.0.1 is too old for Eigenkleid.
  # pins
  resource "eigen" do
    url "https://gitlab.com/libeigen/eigen/-/archive/b2b91f1b3aa9d6ae474388065b607bc7b961ecef/eigen-b2b91f1b3aa9d6ae474388065b607bc7b961ecef.tar.bz2"
    sha256 "3211122ba56d0ca68461fb3676cb397b906d6f37a5409189e4add19a5c235d68"
  end

  resource "miniaudio" do
    url "https://github.com/mackron/miniaudio/archive/877ea4a7c2601c7b0f2a44e83dfac42e6470fea6.tar.gz"
    sha256 "b142cefa199ec27cfe77c5da7514d4a82fdc208444dd0abef947efeada14b60d"
  end

  resource "stb" do
    url "https://github.com/nothings/stb/archive/21866938dc8288aec83f31bb02e655a0d3847cd7.tar.gz"
    sha256 "53acae7521c3456309e5ca44a738819040e2c458b1a8e808d2950abbea5e146c"
  end

  resource "miniz" do
    url "https://github.com/richgel999/miniz/releases/download/3.1.2/miniz-3.1.2.zip"
    sha256 "f0446d863f9c19926ad9483c523fdc42e42b8d4a6a431d27e09d49c79a140d9a"
  end

  resource "isocline" do
    url "https://github.com/daanx/isocline/archive/d55a58139badbe83d61c5d89954fa5bddcabe6d7.tar.gz"
    sha256 "5af3ce0381ee0278f42c6d3cce837a6106adde4ef9f2375adbbf75431791813a"
  end
  # end of pins

  deny_network_access!

  def fetch
    system "cargo", "fetch", *std_cargo_fetch_args
  end

  def install
    resource("eigenkleid").stage(buildpath/"vendor/Eigenkleid") if build.stable?
    %w[eigen miniaudio stb miniz isocline].each do |r|
      resource(r).stage(buildpath/"target/downloads/#{r}-src")
    end
    # The command "mex" needs its headers after the installation too.
    inreplace "vendor/Eigenkleid/CMakeLists.txt", "${PROJECT_SOURCE_DIR}/Eigenkleid/mex", opt_pkgshare/"mex"
    pkgshare.mkpath
    cp_r "vendor/Eigenkleid/Eigenkleid/mex", pkgshare

    # Without this line, Homebrew compiles for a small size, not for speed.
    ENV["HOMEBREW_OPTIMIZATION_LEVEL"] = "O3"
    system "make", "install", "PREFIX=#{prefix}", "OFFLINE=1", "SYSTEM_PCRE2=1"
  end

  test do
    assert_equal "2", shell_output("#{bin}/ek -e 'disp(1+1)'").strip
    assert_match "usage: eigenkreide", shell_output("#{bin}/ekg --help")
    (testpath/"twice.c").write <<~C
      #include "mex.h"
      void mexFunction(int nlhs, mxArray *plhs[], int nrhs, const mxArray *prhs[]) {
        plhs[0] = mxCreateDoubleScalar(2 * mxGetScalar(prhs[0]));
      }
    C
    assert_match "42", shell_output("#{bin}/ek -e 'mex twice.c; disp(twice(21))'")
  end
end
