# Accessibility

Leonida should work for everyone, whichever way they use their computer or phone. This page says what works today and what doesn't yet. It covers the app, Leonida Panel and the website.

Leonida hasn't been audited against a standard like WCAG, and hasn't been tested thoroughly with screen readers. What's below comes from how it's built.

## What works today

- **Keyboard:** on a computer, buttons, tabs, menus and fields can be reached with Tab, and what's focused has a visible outline. The slider connects and disconnects with Enter, Space or the arrow keys, the arrow keys move between Settings' tabs, and Escape closes dialogs and menus
- **Screen readers:** switches, tabs, menus and dialogs say what they are, and buttons with only an icon have a name. Results like a finished refresh are marked as status messages
- **Less motion:** with reduced motion on in your system, animations are cut down or left out
- **Contrast:** main text is at least 10 to 1 against its background, and most other text is above 4.5 to 1
- **More than color:** ping times are written out next to their color, and errors are written in words
- **Without a drag:** on a computer, the keyboard works the slider without one. On Android, the widgets and the quick settings tile connect with a tap

## What doesn't yet

- The app doesn't zoom, and has no setting for bigger text
- The faintest text, like small notes, and red errors fall to about 4 to 1 on lighter boxes, under the 4.5 to 1 that WCAG asks for
- The menu from a right click or a long press doesn't take the keyboard's focus when it opens
- There's only a dark theme, and no high contrast one
- Leonida, the panel and the docs are only in English

## Tell us

If something is hard or impossible to use, please open an [issue](https://github.com/Parsa3323/Leonida/issues/new/choose). Say what you were trying to do, your system, and the screen reader, keyboard or other tool you use. These count as bugs, not as extra wishes.

If you change Leonida's look or controls, check your change with only a keyboard and with reduced motion on. More about helping is in the [contributing guide](CONTRIBUTING.md).
