<p align="center">
  <img src="docs/banner.webp" width="100%" alt="Plushling, a tiny desktop pet for Claude. A robot, a dragon and a bunny sit on a desktop. Small cards above them say that one chat is working, one is done and one has a question.">
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-5a3f88?style=for-the-badge" alt="For Windows 10 and 11">
  <img src="https://img.shields.io/badge/memory-2%20MB-2e9e63?style=for-the-badge" alt="2 MB of memory">
  <img src="https://img.shields.io/badge/Rust-no%20browser%20inside-ef6a3f?style=for-the-badge" alt="Written in Rust, no browser inside">
  <img src="https://img.shields.io/badge/offline-no%20account-3b4766?style=for-the-badge" alt="Works offline, no account">
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#what-it-shows">What it shows</a> ·
  <a href="#make-your-own-pet">Make your own</a> ·
  <a href="#share-pets">Share pets</a> ·
  <a href="#how-light-is-it">How light is it?</a> ·
  <a href="#licence">Licence</a>
</p>

Claude is busy, so you do something else, and then you keep going back to check. Let your pet do that. It sits on top of your apps and acts out what your Claude Code chats are doing.

<p align="center">
  <img src="docs/demo.svg" width="860" alt="Basil, a small green dragon, sits on a desktop beside a chat about a tea shop website. He types while Claude works, tilts his head when it has a question, looks worried when the connection is lost, and cheers when the website is done.">
</p>

- 🧸 **Your own plushie on your screen.** Make a pet from a photo, and it keeps looking like the real one.
- 💬 **One look is enough.** The card says which chat it is and what was said last. One click opens it.
- 🪶 **Made for weak laptops.** About 2 MB of memory, next to no processor time, no video memory.
- 🔒 **Private.** It never connects to the internet.

## Install

Paste this into a Claude Code chat:

> Please install this plugin for me: run `claude plugin install plushling --marketplace https://raw.githubusercontent.com/SebastianDanci/plushling/main/.claude-plugin/marketplace.json` (using the program `CLAUDE_CODE_EXECPATH` points to if `claude` isn't found), then set `"autoUpdate": true` on `"plushling"` in `plugins/known_marketplaces.json` inside `CLAUDE_CONFIG_DIR` or `~/.claude`.

Then open a new chat, and a small bunny called Pip waves hello. You don't need Git or any other tool.

<details>
<summary>In Claude Code you can also type this yourself</summary>

```
/plugin install plushling --marketplace https://raw.githubusercontent.com/SebastianDanci/plushling/main/.claude-plugin/marketplace.json
```

To turn on automatic updates afterwards: `/plugin` -> **Marketplaces** -> `plushling` -> **Enable auto-update**.

</details>

## What it shows

| <img src="docs/working.webp" width="110" alt="Basil types on a laptop"> | <img src="docs/asks.webp" width="110" alt="Basil tilts his head"> | <img src="docs/done.webp" width="110" alt="Basil cheers"> | <img src="docs/failed.webp" width="110" alt="Basil looks worried"> | <img src="docs/resting.webp" width="110" alt="Basil rests with a cup of tea"> |
| :-: | :-: | :-: | :-: | :-: |
| **types** | **tilts its head** | **cheers** | **looks worried** | **rests** |
| Claude is working | a chat needs your answer | a chat is finished | something went wrong | nothing is going on |

If you have several chats, it shows the most urgent one.

- **Drag it** wherever you like. It stays there.
- **Right-click it** to switch pets, change its size or hide it.
- **Win+Alt+P** hides it and brings it back.
- It steps aside by itself while a game or a video fills the screen.

Pip the bunny, Basil the dragon and Sprig the robot come along. The real fun is your own.

## Make your own pet

Type `/plushling:create-pet` in a chat and drop in a photo or a drawing, or just describe who it should be. Claude does the rest on your own computer. It doesn't have to ask you for permission at every step, because the pet maker can't do much: it opens pictures and drawings, and it saves pets.

The best photo shows it from the front, standing straight, in even light, without big creases, and with its arms visible.

## Share pets

Every pet is one small file that ends in `.pet`.

- **Save yours:** right-click your pet > **Pet** > **Save this pet to share**.
- **Add one:** drop the file onto your pet, or right-click it > **Pet** > **Add a pet someone shared**.

A pet file holds a name and a picture, and nothing that could run. Your original photos are never in it. Pets made for Codex can be added the same way.

## How light is it?

| | Memory | Processor (of one core) |
| :- | :- | :- |
| Resting | 1.7 MB | 0.01 % |
| Busy, with its card open | 2.0 MB | 0.12 % |
| Hidden | 2.0 MB | 0.00 % |

It uses no video memory of its own. This was measured with the finished program on a fast Windows 11 laptop, by counting everything the program keeps for itself and every processor cycle it uses. Task Manager usually shows less. A slow laptop needs a few times the processor share, which should still be below 1 %.

There is no browser inside: it is one small program of about half a megabyte, written in Rust. The pet maker is a second program that only runs for a moment when it is needed.

## Privacy

Everything stays on your computer. The pet reads the small status files and chat logs that Claude Code keeps there anyway, and it never connects to the internet. (Claude itself does, as always: a photo you drop into a chat goes to Claude like any other.)

The folder `.plushling` in your home folder holds your pets (`pets`), what they were made from, so that they can be changed later (`recipes`), and files from making them, which are cleared away after two weeks (`work`).

## Good to know

- It sees Claude Code chats on this computer: in the Claude desktop app, in a terminal and in VS Code. It can't see ordinary Claude chats or tasks that run in the cloud.
- You answer and approve in Claude itself, not on the pet.
- The program is new and has no paid signature. If Windows' Smart App Control is switched on, it may block it.

**Update:** ask Claude to run `claude plugin marketplace update plushling` and `claude plugin update plushling@plushling` (using the program CLAUDE_CODE_EXECPATH points to if `claude` isn't found), then open a new chat.

**Remove:** right-click the pet > **Turn off**. Then ask Claude to run `claude plugin uninstall plushling@plushling`, and delete the folder `.plushling` if you don't want to keep your pets.

## Build it yourself

You need 64-bit Windows with Microsoft Edge, and [Rust](https://rustup.rs) with the `stable-x86_64-pc-windows-gnu` toolchain.

```
cargo test --workspace
./pack.ps1
```

The finished plugin is then in `dist`. To use your own build, run `claude plugin install plushling --marketplace ./dist`.

`crates\pet` is the program on the screen, `crates\maker` makes and manages pets, and `crates\kit` is what both share. The pets that come along are the drawings in `pets`.

## Licence

Free for personal use. You may use Plushling, change it for yourself, and pass it on to friends and family. Making it or a changed version public, even for free, selling it, or earning money with it needs my permission first. Every copy must say that it is based on Plushling by SebastianDanci. The full text is in [LICENSE](LICENSE). The pets you make are yours.

Plushling is an independent project. It is not made or endorsed by Anthropic.
