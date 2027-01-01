# Eigenkreide

## MathWorks code and documentation

- Never look at, fetch, open, search, or copy code from MathWorks, and never use the documentation of
  MathWorks as a source, not in a search summary either.
- When Octave and RunMat do not show a behavior, infer it from how open source code uses it: the
  external packages of Eigenkleid, or a search of public repositories (GitHub, GitLab) for calls of
  the function. Name that basis in the commit or pull request.

## Octave and RunMat code

- Never look at the source code of GNU Octave (its C++ sources and its `.m` library files) or of the
  RunMat program.
- To find how the language or a library function works, use these sources in this order:
  1. The actual behavior of GNU Octave and RunMat as black boxes.
  2. The conditions in the tests of other open source packages (Spinach, Chebfun, MATPOWER, CoSMoMVPA,
     LTFAT and others).
  3. The tests of Octave and RunMat. You can read them to understand the language or a library.
- The documentation of Octave, also the text of its `help` command, is not source code. You can use it.
- You can read the code of the external packages to find why one of their tests fails. Do not copy it.
- For numerical algorithms, these sources show only the expected results. Take the method itself from
  the literature: the paper or book says how the chosen algorithm must work, and a `Ref:` comment names it.
