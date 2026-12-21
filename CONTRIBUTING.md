# Contributing

Thanks for wanting to help. You don't have to write code: a clear bug report, a good idea or a fixed sentence in the docs helps just as much.

## Report a bug or suggest something

Open an [issue](https://github.com/Parsa3323/Leonida/issues/new/choose) and pick the form that fits. Issues are public, so leave out server addresses, links, passwords and keys. Security problems go through the [security policy](SECURITY.md) instead.

## Change the code

**Ask first.** Open an issue about anything bigger than a small fix, so you don't spend time on something that won't be added.

1. Fork the repository and make a branch.
2. Set it up as described in [Build it yourself](README.md#build-it-yourself).
3. Make one change at a time, and leave everything else as it is.
4. Run the checks below, and try the change in the app.
5. Open a pull request against `main`. Say what changed and why, how you tested it and on which system. Add screenshots for anything people see.

### Checks

```sh
npx tsc --noEmit

cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

For Leonida Panel, build its interface before its server:

```sh
cd panel/ui
npm install
npm run build

cd ..
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Run `npm run tauri dev` once before the app's checks, as it downloads the xray and OpenVPN that the build includes.

### Style

- Follow the code around your change, and only comment what the code can't say itself
- Use short, plain words in the app, in sentence case and without exclamation marks
- Keep the look: the colors, spacing and icons that are already there
- Write commits as an instruction, like "Fix the ping of IPv6 servers"
- Talk about a new dependency in the issue before you add one
- Don't change version numbers. That happens with a release

What each file does is under **Where things are** in [Build it yourself](README.md#build-it-yourself).

## Your work and the license

Leonida is [all rights reserved](LICENSE). As an exception, you may copy and change the code to prepare a contribution to this repository, and only for that.

By opening a pull request, you confirm that you wrote the change yourself or may share it, and you give the copyright holder of Leonida a permanent, worldwide, free and irrevocable right to use, change, publish, license and sell it as part of Leonida and Leonida Panel, under any terms. You keep the copyright to your own work. There's no payment for contributions.

Everyone here follows the [code of conduct](CODE_OF_CONDUCT.md).
