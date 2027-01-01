---
name: pet
description: Looks after the desktop pet that floats over the person's apps. Shows, hides or turns it off, switches to another pet, lists pets, shares one with a friend, adds one from a friend, or removes one. Use when the person mentions their desktop pet but doesn't want a new one made. For a new one, use create-pet.
argument-hint: "[on, off, a pet's name, share, add]"
allowed-tools: Bash(~/.plushling/app/plushling-maker.exe *) PowerShell(~/.plushling/app/plushling-maker.exe *) Bash("${CLAUDE_PLUGIN_ROOT}/windows/plushling.exe" start) PowerShell(& "${CLAUDE_PLUGIN_ROOT}/windows/plushling.exe" start)
---

# Look after the desktop pet

What they asked for: $ARGUMENTS

One program does it: `~/.plushling/app/plushling-maker.exe <command>`. Type it exactly like that, in Bash and in PowerShell, without quotes around the program and without `&`, `cd`, loops or pipes, or the person is asked for permission every time. If the file isn't there yet, the plugin was only just added. This puts it there: `"${CLAUDE_PLUGIN_ROOT}/windows/plushling.exe" start` (in PowerShell with `& ` in front).

Keep what you say short and free of technical words.

| They want | Command |
| :- | :- |
| To see which pets they have (`*` marks the one in use), and what each was made from | `list` |
| The pet on the screen, or back again | `on`. It answers `on the screen: yes` once the pet can be seen. If it says anything else, tell the person that |
| No pet any more, also not in new chats | `off` |
| Another pet | `use <name>` |
| To share a pet with a friend | `export <name> <file.pet>`, saved where they can find it, such as their desktop. Their friend drops that file onto their own pet, or right-clicks it > Pet > Add a pet someone shared |
| To add a pet they were sent | `import <file>` |
| To get rid of a pet | Ask first, then `remove <name>`. It goes to the Recycle Bin |
| A pet changed, or a new one | Use the `create-pet` skill |

If they asked for nothing in particular, run `list`, tell them who is on the screen, and name two or three things they can do.

Most things also work without you, and it helps to mention that: a right-click on the pet switches pets, changes its size, hides it or turns it off. Win+Alt+P hides it and brings it back. Dragging moves it.

## If the pet doesn't show up

1. Run `on` and read what it says, then `list`. One pet should have a `*` in front of it.
2. It hides while something fills the whole screen, such as a game or a video, and comes back afterwards. That can be changed in its right-click menu.
3. If Windows says the app was blocked, it is Smart App Control or a virus scanner: the program is new and has no paid signature. Explain that, and leave the decision to the person. Never change a security setting for them.
