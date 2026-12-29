# Signing the Windows downloads

[← Back to the README](../README.md) · [Building](building.md)

[SignPath](https://signpath.org) signs the Windows files for free, as this is an open source project. The
[Downloads](../.github/workflows/downloads.yml) workflow sends them there twice, so that nothing in the setup is left out:

1. The four programs, with [`programs.xml`](../.signpath/programs.xml). They are then packed into the setup and the zip.
2. The setup, with [`setup.xml`](../.signpath/setup.xml).

| Build | Policy | Certificate |
|---|---|---|
| **Run workflow**, or a push to `build-downloads` | `test-signing` | One for testing. Windows does not trust it |
| A tag such as `v1.2.3` | `release-signing`, once `SIGNPATH_RELEASE_POLICY` is set | The real one, of SignPath Foundation |

## Setting it up

At [SignPath](https://app.signpath.io), names in `code` have to be exactly these:

1. **Trusted Build Systems**: add the predefined one for GitHub.com.
2. **Projects**: a project with the slug `skylight` and the repository `https://github.com/COPPSARY/skylight`. Link GitHub.com to it.
3. In the project, two artifact configurations with the slugs `programs` and `setup`. Paste the two files above into them.
4. In the project, a signing policy `test-signing` with the test certificate, and the CI user as submitter.
   `release-signing` is the same with the real certificate, and with someone who approves each request.
5. Install the [GitHub App of SignPath](https://github.com/apps/signpath) for this repository.

Then, for this repository at GitHub:

```sh
gh variable set SIGNPATH_ORGANIZATION_ID -R COPPSARY/skylight
gh secret set SIGNPATH_API_TOKEN -R COPPSARY/skylight
```

The first is in the address of the SignPath pages. The second is the token of the CI user. Without the first, nothing is signed.

When the real certificate is there, this makes tags use it:

```sh
gh variable set SIGNPATH_RELEASE_POLICY -R COPPSARY/skylight --body release-signing
```

## Signing a release

Push the tag as always. SignPath sends an email twice, for the programs and then for the setup. Look at the
commit and the version, and approve. Each waits two hours. After that the build fails and has to be run again.
