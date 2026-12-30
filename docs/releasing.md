# Making a release

GitHub builds the installer from a version tag. The rules are in
[release.yml](../.github/workflows/release.yml) and [check-release.ps1](../tools/check-release.ps1).

1. On a branch, set the version in `Cargo.toml` (all four places). Give the changelog a heading like
   `## 1.2.3 (2027-01-31)`, with what changed below it.
2. Run `./build.ps1`, merge into `main` and push. Wait until every workflow is green.
3. With the owner's yes, tag that commit and push the tag: `git tag v1.2.3`, then `git push origin v1.2.3`.
4. The workflow checks the tag, tests, builds, and makes a **draft** release with the installer, its checksum and
   GitHub's proof of the build. Versions below 1.0.0 are marked as a pre-release.
5. The owner looks at the draft on GitHub and publishes it. Until then nobody else can see it.

A tag is refused when it doesn't match the version in the code, when its commit isn't on `main`, or when the
changelog says nothing about it. Then nothing is released. Fix the cause and use the next version, because a tag
that was pushed once shouldn't move.

To try the build without a release, start the **Release** workflow by hand on GitHub, under **Actions**.
