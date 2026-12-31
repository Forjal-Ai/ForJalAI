# ForJalAI

> Forge your AI at home.

**English** · [Español](README.es.md)

ForJalAI is a Windows app that puts an AI model on your computer and lets you talk to it. It asks you two questions, picks a model that runs well on your machine, installs it and opens the chat. No account, no command line, and what you write never leaves your PC.

![ForJalAI recommending a model for this computer](docs/images/start-en.png)

**[Download the latest version](../../releases/latest)** · Windows 10 or 11, 64-bit · 8 MB, plus the model you choose

## What you can do

- **Chat** with a model that runs on your own computer. Conversations are saved on your disk. You can attach PDF, Word, Excel, PowerPoint, CSV and ZIP files, text and code, and images if the model can see them.
- **Code.** Open a folder and ask about it: the model reads the files, finds where something happens and proposes changes. Nothing is written until you say so, and every change can be undone.
- **Give it tools.** Connect apps (MCP servers), each one locked in a container that only sees the folders you allow. Add skills: instructions the model loads when a task needs them.
- **Get the most out of your hardware.** See how fast each model writes on your computer, let ForJalAI look for faster settings, and keep them only if you like the result.

![A conversation in ForJalAI](docs/images/chat-en.png)

## What it runs, and how fast

ForJalAI installs the engine it needs: [llama.cpp](https://github.com/ggml-org/llama.cpp) works on almost any PC, with NVIDIA or AMD cards or with no card at all. [Strata](https://github.com/Niko1221/Strata) and [Basalt](https://github.com/jesdga95/basalt) are there for cards that can use them.

These are some of the models it offers. We measured them with llama.cpp 1.2.0 on the same computer, a Ryzen 5 5600X with 32 GB of memory, with two different cards and with none, writing ordinary text. On yours it will be different, and ForJalAI tells you.

| Model | Download | Radeon RX 6650 XT, 8 GB | GeForce RTX 3060, 12 GB | No card | Coding tasks solved |
|---|---|---|---|---|---|
| MiniCPM5 2B | 1.6 GB | 129 tokens/s | not measured | 27 tokens/s | 0 of 5 |
| Gemma 4 E4B | 4.7 GB | 96 tokens/s | not measured | 20 tokens/s | 5 of 10 |
| Ornith 1.5 9B | 5.8 GB | 52 tokens/s | 78 tokens/s | 8 tokens/s | 7 of 10 |
| gpt-oss 20B | 12.1 GB | 29 tokens/s (*) | 67 tokens/s (*) | 15 tokens/s | 10 of 12 |

(*) It does not fit whole on the card, so the computer's memory does part of the work.

A token is a piece of a word. You read at about 5 per second.

When a model rewrites a file with a small change it goes faster, because the engine gets ahead with text it has already seen. On the RTX 3060, with a TypeScript file, that takes gpt-oss 20B from 66 to 167 tokens/s, and Ornith 1.5 9B from 115 to 230.

## Installing it

1. Download `ForJalAI_…_x64-setup.exe` from the [latest version](../../releases/latest) and open it.
2. Windows will say it protected your PC, because ForJalAI is not signed: a certificate costs money every year. Click **More info** and then **Run anyway**. If you want to check the file first, each version publishes its SHA-256, and this command gives you yours:

   ```powershell
   Get-FileHash .\ForJalAI_0.1.0_x64-setup.exe
   ```

3. Click **Get started**.

It does not ask for administrator rights. When you uninstall it, you choose whether your conversations and your models go too.

## What it connects to

Your questions, the answers and your files stay on your computer. There is no account, no statistics and no ads. ForJalAI only goes online for this:

| Where | What for |
|---|---|
| GitHub | To see which versions of the engines there are and download them, and to tell you when there is a new ForJalAI. You can turn that last one off in Settings |
| Hugging Face | To download the models you choose |
| AMD | Libraries that some engines need on Radeon cards |
| PyPI, npm and nodejs.org | When preparing an engine that uses Python, connecting an app or installing the packages of a project |
| Microsoft | Only while installing, if WebView2 is missing |

Strata downloads its own models and engines with its own installer. An app you connect only goes online if you let it.

## What to expect

This is an early version. Known limits:

- Tested on Windows 11. It should work on Windows 10, but nobody has tried it yet.
- Speed tests and automatic tuning only work with llama.cpp for now.
- When you update llama.cpp, your models move to the new version on their own, unless one does not start with it. With Strata and Basalt you have to set the model up again.
- A small model makes mistakes with a lot of confidence. Check anything that matters.

If something goes wrong, **System › Diagnosis** prepares a report with no conversations in it. You read it before copying it, and it is never sent on its own. [Open an issue](../../issues) and paste it there.

## Building it

See [CONTRIBUTING.md](CONTRIBUTING.md). The code and its documentation are written in Spanish; issues and pull requests in English are welcome.

## Support it

ForJalAI is free. If you find it useful, you can [help with a donation](https://www.paypal.com/paypalme/ForJalAI). [Reporting what breaks](../../issues) helps just as much.

## License

ForJalAI's source code is released under the [MIT License](LICENSE). Copyright (c) 2026 WasFi99.

**The name "ForJalAI" and its logo are not covered by that license.** The MIT License applies to the code, not to the brand: you may use, modify and redistribute the code, but a modified version may not be called "ForJalAI" or use its logo without permission.

Third-party components bundled with the app have their own licenses; you can read them under Settings → About → "Third-party licences". Engines and models are downloaded separately and have their own licenses too.
