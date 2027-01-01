# SPDX-License-Identifier: MPL-2.0
class Eigenkreide < Formula
  desc "Numerical computing with matrices, at a prompt (ek) and with graphics (ekg)"
  homepage "https://github.com/Eigenkleid/Eigenkreide"
  license "MPL-2.0"
  head "https://github.com/Eigenkleid/Eigenkreide.git", branch: "main"

  stable do
    url "https://github.com/Eigenkleid/Eigenkreide/archive/refs/tags/v0.2.1.tar.gz"
    sha256 "48aac8f7f615d59b00136c347b6bfc3873b7f1bf176be9ab0fd6f1f27c0e4d01"

    resource "eigenkleid" do
      url "https://github.com/Eigenkleid/Eigenkleid/archive/refs/tags/v0.2.1.tar.gz"
      sha256 "c1c02f4f8b0bed6791dae3c8dc3289c16301a93532ea1d788832ab940e0ecdfd"
    end
  end

  depends_on "cmake" => :build
  # The static library becomes a part of the programs, which read MAT-files of version 7.3 with it.
  depends_on "hdf5" => :build
  # Only its header, which has all the code.
  depends_on "miniaudio" => :build
  depends_on "rust" => :build
  depends_on "miniz"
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

  # The versions that Eigenkleid pins; release.py writes this part. With Eigen 5.0.1, qz fails for some matrices.
  # pins
  resource "eigen" do
    url "https://gitlab.com/libeigen/eigen/-/archive/b2b91f1b3aa9d6ae474388065b607bc7b961ecef/eigen-b2b91f1b3aa9d6ae474388065b607bc7b961ecef.tar.bz2"
    sha256 "3211122ba56d0ca68461fb3676cb397b906d6f37a5409189e4add19a5c235d68"
  end

  resource "stb" do
    url "https://github.com/nothings/stb/archive/21866938dc8288aec83f31bb02e655a0d3847cd7.tar.gz"
    sha256 "53acae7521c3456309e5ca44a738819040e2c458b1a8e808d2950abbea5e146c"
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
    %w[eigen stb isocline].each do |r|
      resource(r).stage(buildpath/"target/downloads/#{r}-src")
    end
    # Without this line, Homebrew compiles for a small size, not for speed.
    ENV["HOMEBREW_OPTIMIZATION_LEVEL"] = "O3"
    system "make", "install", "PREFIX=#{prefix}", "OFFLINE=1", "INSTALLED=pcre2,miniz,miniaudio"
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
