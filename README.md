<p align="center">
  <img src="icon.png" alt="marcterm logo" width="128" />
</p>

# marcterm

marcterm is a terminal emulator for desktop and Android, built in Rust with [Freya](https://github.com/freya-rs/freya).

![marcterm desktop showing a project sidebar and split terminal panes](screenshot.png)

## Features

- **Local and remote terminals:** Run locally on desktop or connect to your server from desktop or Android.
- **Session handoff:** Pick up a running session on another device.
- **Workspace sync:** Keep projects, tabs, and pane layouts in sync across devices.
- **Split panes:** Split, resize, and swap panes on desktop.
- **Tab groups:** Name and group desktop tabs.
- **Keyboard shortcuts:** Switch tabs, focus panes, or toggle the sidebar.
- **Git worktrees:** Find branches, open terminals in worktrees, and manage them with [marcgit](https://github.com/marc2332/git).
- **Git and PR status:** See diff stats and pull request status in the sidebar.
- **Worktree cleanup:** Archive merged or inactive worktrees, or ones with closed PRs.
- **Android controls:** Tap Esc, Tab, Ctrl+C, and arrow keys. Fit remote terminals to your screen.
- **Program resume:** Opt in to relaunching supported programs after a Linux server restart.
- **Terminal fonts:** Customize font size and family. Maple Mono NF comes bundled.

## Configuration

### Server (`~/.config/marcterm-server.toml`)

```toml
listen = "127.0.0.1:8787"
shell = "bash"
# data_dir = "/path/to/server-state"

# [resume.trust.pi]
# command = ["pi", "--session", "{uuid}"]

# [resume.detect.gitui]
# match = ["gitui"]
# directories = ["~/Projects"]
```

### Client (`~/.config/marcterm.toml`)

```toml
font_size = 14.0
# font_family = "Cascadia Code"
```

## License

[MIT](LICENSE.md).
