# Changelog

## 0.1.103

- Windows releases sign their update manifest again (#973): (3b481ece9)

## 0.1.102

- Deleting a worktree stops its leftover dev servers and finishes (#970): (100288fe8)
- A worktree's only session can't be closed by accident (#971): (2e3067735)
- Settings has an App language choice, with a Simplified Chinese interface (#967): (cd4df8d75)
- Menus and popups no longer blink the browser page (#969): (168946dfa)
- Homebrew installs from usezoes/tap (#968): (8103f133a)
- The chat composer stays in place while you type (#964): (e6d842671)
- Landing page mascots let you explore a session restore fix (#966): (efb04412f)
- pocketd idles on less CPU and opens long chats faster (#961): (124462699)
- New session follows Runs in, and Settings menus keep the wheel (#962): (fb38eedf7)
- Android screens read faster, so recorded tests run in half the time (#946): (5fe8b1fa6)
- Tests recorded on a Simulator device run again on any other (#944): (4580d9954)
- Pin notes on a Simulator device's screen for the agent to fix (#943): (a3034e630)
- Turn Simulator devices off, erase them and add new ones (#942): (4c8fc3600)
- Drop an app on a Simulator device to install and open it (#941): (d9b1d195d)
- The Simulator shows what an app logs, and why it crashed (#940): (fad85b3e0)
- One agent at a time uses a device, and you can take it over (#939): (9755d616d)
- The Orchestrator card stays above Remote agents on mobile (#958): (676f59fb7)
- Add an illustrated thumbnail to the remote handoff guide (#909): (42653d6e6)
- docs(web): distinguish shared coding-agent workflows (#954): (28f8690a5)
- docs(web): compare terminal-first parallel agent workflows (#936): (084f5aff1)
- docs(web): resume copied Claude Code transcripts by path (#915): (7029320b8)
- The Simulator tab shows the devices of your linked machines (#938): (09ce4e611)
- The Simulator tab shows Android devices on Linux and Windows (#937): (3eaae3feb)
- The Zoes homepage shows parallel agents and interactive code reviews (#956): (b60397c9b)
- The README shows Zoes in action and explains how to get started (#955): (12f7c33f2)
- An open Simulator tab loads pocketd's new page after it restarts (#945): (27fefdc24)
- Automation runs open as a chat for every agent (#950): (82aa23c91)
- A failed move shows what the agent printed before it exited (#948): (294e51d37)
- The model menu lists Mistral Vibe's models (#927): (4cb0a22d7)
- Hovers and clicks land under the pointer in a zoomed window (#926): (70742fa92)
- Zoes website links point directly to usezoes/zoes (#935): (3814aa1c7)
- Zoes Dev updates itself to main's newest build (#934): (47e32870f)
- fix(desktop): move local files to the Trash on Linux (#724): (30b5b0e36)
- The Simulator tab shows every device on a native canvas (#932): (b03359743)
- The working line shows the agent's current step and opens on click (#931): (945eb3ac6)
- chore(web): remove blanket free and no-paid-tier claims (#930): (577516325)
- HTML pages an agent links open on iPhone from outside the project (#929): (ef0df5a03)
- Zoe watches a new worktree get made over a dithered sky (#919): (cb906ba2d)
- Agents spread delegated work across Machines (#925): (d02a28d0b)
- The composer no longer shows "Working · esc to stop" (#924): (110b273e2)
- Chat panes can't be dragged narrower than the chat fits (#921): (a477b04c8)
- The account usage popup stays inside the chat pane (#918): (b1a0ece88)
- Dictated words show in the prompt while you speak (#916): (9ce879cd2)
- The homepage shows agent handoffs, checkpoints and GitHub reviews (#914): (56fbbf73f)

## 0.1.101

- The homepage shows how coding agents work in Zoes (#912): (f4f8a7861)
- HTML pages open as a floating peek that zooms in (#911): (896aea8a2)
- The composer shows where a prompt runs in a well above the box (#910): (76724e6d1)
- A blue glow rims the browser page while an agent drives it (#905): (f06d7c037)
- Dictate a prompt from the composer with Claude Code's voice (#906): (af55fae75)
- The sign-in screen offers to continue without an account (#908): (0345bb64f)

## 0.1.100

- Image previews open when a .png file holds JPEG data (#903): (bcb6eff4)
- Windows shows Minimize, Maximize and Close in each screen's top bar (#902): (16d31cb3)
- A task an agent hands to a linked host no longer adds a sidebar row (#899): (4dacb9e0)
- Homebrew install steps tap and trust the cask first (#900): (8449a8d0)
- Agents wait less to open a page, take a screenshot and stop a recording (#860): (0f27e505)
- The Mac app installs with Homebrew (#897): (dde7a846)
- Avoid redundant parent walks and stop when changed files fill the page (#887): (846bc2e2)
- docs(web): explain when parallel agents need a workspace (#898): (54a0ef70)
- Linux and Windows desktops update themselves (#893): (0b430c42)
- The agent's browser tab goes to any site, and its user can step in (#889): (c24fa967)
- Match nested folders in desktop search includes (#886): (4dc55015)
- Windows gets its Minimize, Maximize and Close buttons (#896): (fe2ff02f)
- Windows keeps redrawing the window after it was hidden or just opened (#894): (7eb48e91)
- Scrolling on macOS no longer stalls waiting for a Metal drawable (#890): (ee4b2b54)
- Push retries work at the time the relay reports (#884): (baa70509)
- Chat tables select across cells when a drag leaves its first cell (#883): (6d25891f)
- Run the protocol golden tests with the same glob as CI (#885): (5716e945)
- Bots show worker tasks, decisions and comments in one inbox (#881): (dbe0566c)

## 0.1.99

- Desktop text on macOS is drawn as thick as before #738 again (#879): (fd0e56796)
- Host previews open any server the host's user runs, not only Terminal ones (#876): (9e0c4813c)
- The Zoes API limits floods and oversized requests (#877): (ef09a5413)
- Toasts show over a browser page instead of under it (#875): (07aa1fa2f)
- Animations no longer redraw the whole window at every step (#873): (d52be4ac1)
- Clarify another folder versus another computer in the session move guide (#856): (4853f2dd6)
- Bots follow each request as one goal, check it and retry within a limit (#852): (5eed7ed20)
- A new bot's first message follows its owner's language and recent work (#872): (c3badb0c9)
- Bots remember Project conventions, learn from corrections and review sessions (#854): (b372ad77c)
- Agents can request a private credential for one approved action (#821): (3fca334da)
- Agents can test web apps in a private browser tab beside the chat (#820): (dac66c7f2)
- Move ready updates to the rail above Settings (#871): (be20918a8)
- Bots suggest next steps from their failed work (#853): (e5c3861dc)
- Mirror a host bot's ask when the host writes it (#866): (1b977cdc2)
- Stub gh in the new-worktree error test so it doesn't wait on the host's real gh (#865): (1d0325c2d)
- The Antigravity e2e test puts its fake agy on a fish login shell's PATH too (#863): (16bb1883d)
- Cancel-tree e2e: keep the middle session in its turn until the interrupt (#862): (6486158bd)
- Bot e2e tests stop flaking and a prompted Codex chat counts as working (#861): (8c0fb0ec7)
- The 51 MB bundle e2e test gives pocketd time to pack before the card (#868): (8f7ec98dc)
- The orch follow-up tests wait for the follow-up to settle (#869): (d0fe6e136)
- Fix flaky holder relay test: read the whole output before expecting EOF (#867): (43390f7fa)
- A hand-off to a bot reports the bot's answer to it, not its kickoff reply (#859): (f178123be)
- A bot's first run ends on its host before its owner's computer reads it back (#858): (026256c6e)
- Zoes shows a mascot animation while it restarts to update on macOS (#843): (2ed6f9a01)
- Open HTML file links in the iOS chat preview (#835): (a3a33361a)
- A thread moved to another machine stays a thread there (#844): (b5e958546)
- A Codex chat keeps its Zoes tools across a pocketd upgrade (#842): (fa98baefd)
- feat: zoes bot (#738): (98a35f1d3)
- Chat replies parse once when they first come into view (#839): (0b2c395c1)
- Opening a sidechat's model picker no longer opens the main chat's (#838): (ccdf5fbfa)

## 0.1.98

- Show progress while the first prompt transfers chat context (#832): (9cd209a0)
- Chat hides the empty reply footer after context compaction (#831): (b2043ba3)
- fix(desktop): keep long slash commands inside the suggestion menu (#830): (7276c8ce)
- The landing page gains a filterable Board and an animated headline (#829): (ef3e7b6b)
- Keep the borders of stacked chat composer cards continuous (#828): (43ec40c8)
- Long chats update faster while replies stream and Find is open (#822): (5f20d6e7)
- Document how to switch chat providers with editable context (#827): (b4981122)
- docs(web): clarify Conductor comparison for Mac users (#825): (7c9e441c)
- Chats can switch providers with an editable context handoff (#817): (22e66f79)
- Let users dismiss Agent updates before and during updates (#823): (b1decb3b)
- iOS can preview HTML pages rendered outside the project (#816): (f59ae2d5)
- HTML previews open at the right size and keep the controls clear (#815): (4f042022)
- The iPhone composer keeps its text above the pills with an image attached (#818): (9174676b)
- The landing page scrolls cleanly on phones and shows its demos as desktop miniatures (#819): (dd63d2be)

## 0.1.97

- Mac browser tabs open dev servers on linked hosts (#805): (d0c8306e3)
- The website shows a live Zoes window and a feature tour drawn from source (#810): (0df868e87)
- HTML pages an agent writes open in a preview with Preview and Source (#783): (62f67b655)
- Zoes runs GitHub Copilot CLI, Kimi Code CLI, Cline and Mistral Vibe (#807): (6f414d736)
- SSH machines can update pocketd even when /tmp is full (#808): (1fa302532)
- Agents show the images they make or take in their reply (#800): (2bf9d4d45)

## 0.1.96

- The Windows release builds its setup .exe again (#799): (6977d2e0)
- A turn that pulls or switches branch counts only its own changes (#796): (59cc50e3)
- Hovering a quote in a sent prompt shows no tooltip (#798): (b8107671)
- Open in Zoes links wait out a slow start (#793): (df5a8c75)

## 0.1.95

- New session page fills its card, with no empty bar on top (#790): (9011fb059)
- zoes host add returns without waiting for the install (#779): (51dd6d615)
- README opens with a recording of the app instead of a still (#787): (b2a07a9c5)
- Long PR comments fade out above Show more, over glass too (#786): (6006f747c)
- A timed-out or cancelled command on a host ends what it started too (#784): (4f9187293)
- Changes rows give the file name the hover buttons' room until hovered (#785): (4c0779d4d)
- Images show in a chat running on another machine (#782): (355668d7a)
- Sessions and worktrees on a lost machine can be deleted (#781): (9567a349f)
- Sessions start on a machine that already has the repo or just signed in (#780): (04e903b8b)
- A host's dev server opens in a browser tab here, through its pocketd (#771): (e543df1a6)
- Ignored-file lists scroll in the Add to and Move dialogs, with only env files ticked (#778): (7232c5694)
- Linux installs with one command and Windows with a setup .exe (#777): (67e0020e2)

## 0.1.94

- pocketd runs the zoes command as pocketd zoes (#775): (a5d0e81fb)

## 0.1.93

- Hosts behind instabox's SSH gateway link, and can be added from the CLI (#765): (31bf1652)
- Bot comments in a PR's Conversation read as tables and folds (#768): (41aa1bc9)
- fix(desktop): re-register pocketd when launchd lost its agent after a reboot (#766): (82b4285a)
- Projects and sessions can go to a machine that doesn't have the repo (#762): (f4b308b5)
- fix(desktop): restore chat line breaks when closing a split pane (#758): (cb6708a9)
- The hosts' git poll leaves this Mac's watched trees alone (#761): (27610e97)
- Terminal programs can copy to the clipboard with OSC 52 (#760): (6badc189)
- Git refresh reads a tree when it changes, not every 2 seconds (#757): (ad40b112)
- Machines shows Zoes Cloud for machines signed in to your account (#756): (51d3426b)
- Machine pickers show one line per machine, dimmed when it can't be picked (#754): (c2c69dba)
- A session started on a host can move to this Mac, and a refused move says why (#755): (7366d979)

## 0.1.92

- A failed session move shows in a modal you can cancel or retry (#752): (52f32c60f)
- Top bar gives its row to the panes, and chats open a sidechat beside them (#751): (d47cd4459)
- Previews show as a tab, + opens beside the chat, and machine UI polish (#749): (87565b497)
- Machines: one sidebar, permissions, moves, shared tasks, host links and Cloud sessions (#742): (f3d6e86d5)
- fix(desktop): show a picture of web pages under menus and modals instead of a blank pane (#740): (ce9ffd0ca)
- Add account menu no longer opens with a divider line (#739): (0637c8148)
- Chat shows html_render pages inline and opens images with a zoom (#734): (eebd4781d)
- feat(desktop): in-app browser on Linux, in Chromium (CEF) (#735): (7ddf8323b)
- feat: checkpoint each chat turn, show what it changed, and edit a chat from an earlier message (#707): (2bd39677f)
- feat: Add to chat types each quote inline in the composer (#736): (a5cb349da)
- Dark menus and modals are darker glass, like Raycast's (#737): (1d101a1d6)
- feat: chat composer suggests a next message after each reply (#733): (162f7196f)
- fix(ios): retry adding a TestFlight build to its group while the group 404s (#732): (4ff28926f)

## Unreleased

- Existing machines now start at Ask me first for agent requests. This Mac starts at Nothing. Change these in Settings › Machines.

## 0.1.91

- feat: run sessions on Boat cloud machines (#728): (d23f2b03c)
- fix(desktop): open links in the system browser on Linux, where pages can't open in the app (#727): (221599382)
- feat: chat shows images in a lightbox and html_render pages as cards (#730): (d01dc2a5c)
- fix(desktop): closing a worktree's last tab opens the New session page (#729): (d37e52313)
- The landing page shows how agents work across machines (#726): (c4c8d9aa3)
- feat: show and drive the Mac's iOS Simulator from Zoes desktop and iOS (#725): (cbf765ae6)
- fix(desktop): Focus pane leaves GNOME's workspace keys, and Keyboard settings warn about desktop keys on Linux (#723): (6e440da11)

## 0.1.90

- feat(desktop): add Zoes to the Linux app menu and Windows Start menu (#721): (740562cc)
- Background image shows only on the New session page (#720): (110e36f7)
- fix(ios): call the notification-tap completion handler on the main thread (#719): (9bdd8c46)
- fix(desktop): Providers rows round their hover at the card's corners and track the pointer (#718): (fdd39b89)
- Site and README point iPhone users to the TestFlight public beta (#717): (dceecd63)

## 0.1.89

- fix(pocketd): retry a host that refused the key when a phone or desktop says hello (#714): (817c7b67)
- feat(desktop): new tab in a worktree, PR tab states, #121212 pane card (#715): (7ee119d4)
- feat(desktop): window shell — panes, panel tabs, side panel (#709): (92cb5a42)
- feat: regenerate a worktree's title from its latest conversation (#708): (2fbd0f59)

## 0.1.88

- fix(pocketd): read a terminal's group from its own tree on Linux (#694): (a0a2fabc)
- fix(desktop): sweep working labels again in dark glass (#697): (8bfbd26c)
- Desktop icons use the Keyline icon set (#696): (c5e5735a)

## 0.1.87

- fix(desktop): name the machine, the OS and the file manager for the OS off macOS (#680): (3a5b42cc)
- fix(pocketd): name the machine for its OS in messages, not always a Mac (#693): (01562a7e)
- fix(desktop): widen the Explorer menu off macOS so its labels fit beside the spelt-out shortcuts (#692): (5cadc85f)
- fix(desktop): give the window corner to the sidebar toggle off macOS (#676): (175d0795)
- docs: call Settings' Hosts page Machines, as it's titled (#681): (7c7251cd)
- fix(desktop): name the app to the OS's notifications (#679): (0b0d8248)
- fix(desktop): play sounds on Linux with pw-play, else paplay (#672): (e1f22175)
- fix(desktop): keep the PR byline clear of its buttons when narrow (#669): (7c42d265)
- feat(desktop): suggest installing and updating agent CLIs from the sidebar (#663): (2c6447f7)
- fix(desktop): register pocketd again when launchd refuses to spawn it (#668): (f7d6a60f)
- fix(desktop): keep delegated outcomes in the transcript, not above the composer (#667): (fe471c99)

## 0.1.86

- fix(cloud): sign and check access tokens with one issuer (#656): (6dddf164)
- feat(desktop): restyle the Board to the new design (#635): (f55edcf4)
- fix(desktop): name the local machine for its OS instead of always "This Mac" (#654): (11e8fc2f)

## 0.1.85

- iOS slides a sent prompt to the top while its reply streams under it (#649): (d6ae8798c)
- feat(pocketd): phones on the Mac's network connect over LAN before Tailscale (#651): (fd29e6879)
- Board tickets get labels you can create, a ticket page, and activity (#648): (c8643c776)

## 0.1.84

- Composer turns to glass when the window is see-through (#645): (4412d626)
- The Bots page leaves the sidebar, rail and palette (#644): (1fc3fe7b)
- fix(chat): sent bubbles keep their skill pills at any zoom (#642): (8151e913)
- feat(desktop): ⌘M minimizes the window (#639): (01987b37)
- Wallpapers render with ordered dithering (#637): (5b07638c)

## 0.1.83

- perf(ios): open chats on a small first page, keep recent chats, survive slow links (#622): (98d506d1)
- Remote Control state comes from pocketd, so every client shows the real switch (#633): (96aedaac)
- feat(desktop): compact the pull request composer (#630): (740fa0b8)
- The right sidebar stays at least 304 px wide when resized (#629): (4f0e5a0c)
- fix(codex): tag a prompt Codex takes into the turn under way as a steer (#627): (b0ef1db5)
- Desktop status pills use one consistent style (#628): (7d2f3b97)

## 0.1.82

- fix: sign-in shows its code, and the web pages move to app.zoes.app (#624): (471c7ce4)
- Composer stays opaque and clone errors no longer overlap fields (#623): (78efa487)
- Activity PR chips sit beside session titles (#621): (7698305b)
- feat(desktop): float the PR merge bar as a rounded glass card (#620): (a51c6819)
- fix(desktop): open the delete worktree sheet at the click (#619): (130da2c6)
- A signed-out Zoes shows the sign-in screen instead of the app (#577): (b0362941)
- fix(pocketd): reconcile running Codex calls on a shown resume (#612): (90326687)
- fix(pocketd): a chat stays Working while its background Workflow runs (#611): (8a5856a2)
- Glass backgrounds stay readable and settings rows stop jumping (#613): (664e2c54)
- feat(desktop): rebuild Settings › Machines to the redesign and drop the relay UI (#594): (91fceebb)
- feat(desktop): Settings › Projects as a filterable table with a machine picker (#588): (02f629d2)
- fix(desktop): match Accounts to the design: neutral switch, state chips, confirm copy (#596): (36d9e369)
- fix(desktop): blocks follow window opacity (#595): (7f92853f)
- feat(desktop): redesign Settings › Accounts as a filterable list (#587): (387b38d2)
- feat(desktop): dim the window behind modals and make sheets opaque (#583): (9934ac62)

## 0.1.81

- iOS: ship iPhone-only for 1.0 (#579): (aa3db701)
- feat(desktop): open the delete worktree sheet once pocketd has inspected it (#576): (c9bf7c9c)

## 0.1.80

- feat(cloud): add the zoes-api Worker for accounts, devices and machines (#525): (15d2b4f4)
- feat(cloud): sign in with Google and Apple (#534): (46e4a11c)
- feat(cloud): relay slots and how each machine is reached (#549): (5437fc4e)
- feat(pocketd): sign in to Zoes Cloud and report this machine (#530): (73943cd6)
- feat(pocketd): serve the account's devices on a TLS port (#533): (248aaf98)
- feat(desktop): sign this Mac in to Zoes Cloud from Settings (#532): (b5cf599b)
- feat(desktop): reach cloud machines directly over pinned TLS (#535): (73cae48c)
- feat(ios): sign in to Zoes Cloud and reach the account's machines (#536): (72db028b)
- Push notifications go through a new relay at push.zoes.app: (4dbacc17)
- Messages and errors say Zoes instead of Anywhere: (fc2b8533)

## 0.1.79

- fix(chat): clear follow-ups echoed with task reports (#572): (67937286)
- The site has terms of service, and the privacy policy covers Zoes Cloud (#573): (c16f5802)
- fix(chat): manage MCP servers from /mcp (#569): (0db6d074)
- fix(desktop): timeline card clears after a drag crosses the rail (#571): (fe59ec15)
- Delete worktree sheet opens at once and fills in what it takes (#567): (b3db00ef)
- fix(desktop): lifted sidebar rows take no fill on a washed sidebar (#559): (32936a70)

## 0.1.78

- feat(desktop): add sidebar delete buttons (#558): (07a117f7)
- fix(desktop): align PR checks and use tick badges (#557): (03f9ca27)
- fix(desktop): ask Claude for its models again when its answer lacks the older ones (#555): (bd98158f)
- fix(pocketd): end Codex commands left running in an ended turn at resume (#553): (63ce49ba)
- feat(desktop): rebuild the PR panel after the new design (#548): (0271a2b8)
- Activity panel's close button centres its x (#550): (559194c2)

## 0.1.77

- fix(pocketd): end a Windows tunnel's powershell once pocketd stops beating (#547): (274288e9)
- fix(desktop): round the Hosts card's top row to the card's corners (#546): (bf4b8064)
- docs: add Windows download, move links to zoes.dev (#545): (2dce304b)
- Reorder hosts on the rail by dragging, with sliding (#541): (c2e766d0)
- feat(ios): swipe home rows one way to show every action (#543): (e69e0bf9)

## 0.1.76

- feat(desktop): host metric cards with GPU, battery, and memory and power by app (#539): (413f91b9)
- fix(pocketd): trash files on another filesystem, and keep a worktree that can't be trashed (#540): (2715ba78)
- iOS session rows swipe with springs; a chat's composer no longer clips (#537): (98cdad3c)

## 0.1.75

- feat(ios): chat and pull request design polish (#531): (982b6f9c)
- feat(desktop): search and replace across files from the Explorer (#522): (08951dac)
- perf(desktop): read git on remote hosts less often while nothing changes (#524): (8b31634f)
- feat(desktop): drop the "Sent from this Mac" list from Privacy settings (#520): (5da2058f)
- fix(pocketd): keep a live session's MCP token past a day idle (#521): (fe1bb838)
- fix(desktop): list an agent's models on the PATH pocketd found it on (#523): (3217829c)
- feat(desktop): dim a chat's background under the text, clear at the sides (#518): (dc3af385)

## 0.1.74

- feat(desktop): show Activity as status groups with a docked preview (#515): (7d522870)
- feat(ios): New Session's project picker shows each project's icon (#516): (89412f46)
- feat: name the cursor-agent provider "Cursor CLI" (#513): (ca429832)
- fix(pocketd): launchd.log stays under 5 MB (#512): (28f6d161)
- fix(pocketd): read an agent's environment on Windows (#511): (d9c42eb3)
- fix(desktop): offer to update an out-of-date host from the delete toast (#510): (ea54321c)
- fix(desktop): the Processes list keeps the wheel until it reaches an end (#505): (e0cca9dc)
- feat(ios): show onboarding slides before pairing (#504): (955250c4)
- fix(desktop): keep a host's install panel inside its pick highlight (#503): (c8247474)
- fix(ios): scroll from rows, match the desktop's threads, keep menus on screen (#499): (b4653bd5)
- feat: hand a session off to and from Windows (#502): (700f65d3)
- fix(desktop): keep Settings › Hosts metric cards readable when a host runs hot (#501): (4268b724)
- fix(chat): a /goal sent mid-turn can run now, and Stop keeps it (#500): (b51e37f5)

## 0.1.73

- fix(pocketd): finish a worktree delete that its subagents' cleanup races (#497): (7a0e4de9)
- feat(desktop): show each host's live resources in Settings › Hosts (#496): (f13b2fce)
- feat(ios): rebuild the iPhone app to the new design (#494): (5ef7a5a0)
- fix(pocketd): show a resumed workflow's agents under its own call (#495): (49220495)
- feat(release): serve downloads and updates from dl.zoes.dev (#493): (8336b603)

## 0.1.72

- feat(desktop): hand a session off from any machine to any other (#490): (8b995401)
- fix(pocketd): end the turn Claude ends past a Stop hook's cap (#486): (cdfa4d3a)
- docs: add a trademark notice for the Zoes name and icon (#487): (96c48bdf)
- feat(desktop): show an automation's runs on its own page (#484): (34f19094)
- feat(desktop): draw a chat edit's diff as a card (#483): (645f0faa)
- feat(desktop): play videos and preview files up to 50 MB (#480): (3e14ef0c)
- fix(security): stop repo config and phone-picked refs from running code (#481): (51654186)
- fix(desktop): show the Enter label beside the sign-in code field (#479): (bd638269)
- fix(desktop): drop the chevron from the composer's host chip (#478): (d6940ca4)
- feat(desktop): open Settings as its own page, without the global rail (#477): (5fa0644c)
- fix(desktop): match the gap under a group's last row to its sides (#476): (dc7bf030)
- fix(desktop): match the drawer's stand-in traffic lights to the window's own (#475): (b0e74362)

## 0.1.71

- fix(desktop): let Stop free a chat whose prompt never echoed (#473): (77edcee4)
- feat(desktop): hide the workspace panel beside a No project draft (#474): (d1153e75)
- feat(desktop): Automations as one overview page, with starters when empty (#469): (5df172ec)
- feat(desktop): draw project and group icons from the pixel pack (#472): (4e309707)
- perf(desktop): shape each font size with one cached CTFont (#471): (3ebf65e8)
- feat(desktop): draw green checks as a seal badge (ui::seal) (#467): (fff65ee6)
- feat(desktop): show a folded project's agents at its row's end (#470): (5e3e748f)
- fix(pocketd): keep a handed-off chat's history on its first prompt (#468): (ebe9cbf4)
- feat(desktop): make the sidebar search field glass on a space's wash (#466): (fa0861fa)
- feat(desktop): global rail, and a Dia-style sidebar collapse with a drawer (#462): (2e6031ce)
- perf(desktop): paint the prompt page's dot field in one layer (#465): (6de8fca1)
- feat: opt-in crash reports and usage statistics (#464): (0308a7f2)
- fix(store): give each process its own desktop.json temp file (#463): (11568f5a)
- feat(desktop): move a chat to a host from a chip under its composer (#460): (68f1a9ac)
- fix(pocketd): keep the access a session was switched to across an upgrade (#459): (fee84a24)

## 0.1.70

- fix(pocketd): give a pocketd with no console a windowless one on Windows (#458): (9535e5e7)
- fix(desktop): offer Local for a project on a host whose pocketd keeps Locals (#456): (0debe16f)
- fix(pocketd): update a Windows host whose task starts pocketd through a wrapper (#455): (48842d1e)

## 0.1.69

- fix(desktop): keep a long path chip inside the chat column (#453): (0130d6bf)
- fix(chat): settle every steer Claude took as one prompt (#454): (bcc78ecc)
- feat(desktop): an unreachable host's space shows a status page and locks its lists (#452): (7ce32a9a)
- feat(chat): show every Add to chat quote as a reply (#450): (f93721c2)
- fix(e2e): end host holders at any depth under a test home (#448): (9523737a)

## 0.1.68

- feat(desktop): wash the window in a space's theme colours (#447): (6d5a4d11)
- feat(settings): edit a saved host, and dismiss a failed pocketd update (#446): (a5888b63)
- fix(pocketd): update a Mac host whose pocketd launchd started as plain pocketd (#444): (050158ab)
- fix(new-session): long branch names no longer overflow the chip row (#445): (2b3c683d)
- fix(ui): every line count uses the sidebar's green and red (#440): (9776b677)
- feat(pocketd): delegate_task adds an unlisted folder on a linked host (#443): (269e70a9)
- fix(chat): a queued message sent now stays on screen until Claude reads it (#442): (adf8e073)
- feat(settings): group GitHub accounts by machine, as Projects does (#441): (5b82e676)
- fix(pocketd): make Windows hosts work without hand patches (#438): (8287c1b8)

## 0.1.67

- fix(sidebar): Threads rows make room for ⋯; a No project send skips the blank frame (#436): (b86c76fd)
- fix(chat): the Tasks list keeps the wheel until it reaches an end (#432): (58dad1a4)
- fix(settings): lay out each project's GitHub account on one row (#435): (4da99a48)
- fix(chat): sub-agent brief spans the dock; panes keep 360pt min (#433): (cae5e15f)
- feat(settings): give Keyboard search its own row, name ⌃⌘1…9 Switch host (#431): (22e29cb6)
- Link previews show a tilted Zoes desktop under the headline (#434): (7b120ed3)
- fix(pocketd): the app's service retires a host service on its home (#429): (2ec12944)

## 0.1.66

- feat(chat): show an Add to chat quote as a reply (#426): (afead340)
- docs(web): rename Anywhere to Zoes across the site, docs, blog and legal pages (#413): (9441394c)
- feat(pocketd): move the data home from ~/.anywhere to ~/.zoes (#419): (4c80b0fa)
- feat(rebrand): the app shows as Zoes, and zoes joins the anywhere command (#417): (54ab1b33)
- feat(worktree): read repo config from .zoes/ and set ZOES_* in sessions (#416): (7944d6ea)
- feat(ios): open zoes:// links beside anywhere:// (#415): (2d92140b)
- fix(composer): list skills in the Threads + composer before it has a project (#422): (0493c749)
- fix(chat): keep a new session's slash prompt until it echoes (#423): (02ed72a2)
- feat(chat): a link's right-click menu offers the other browser (#424): (3f7d9678)
- feat(chat): find in a chat with ⌘F (#427): (8805dd0c)
- fix(chat, inbox): scroll a long Tasks list, wrap long inbox text (#425): (d5641716)

## 0.1.65

- fix(settings): drop the change bar and nav dots, align the alerts heading (#420): (4a1bd5a1)
- fix(hosts): sign in to a Windows host with a password (#418): (5a7a7b4c)

## 0.1.64

- fix: run pocketd, its CLI and the desktop on Windows (#411): (04b8568a)
- fix(browser): a closed tab's page leaves the window (#412): (d8a55ab0)
- feat(inbox): the inbox opens as a popover from the bell (#409): (415de3da)
- feat(settings): revamp Settings with live search, per-row reset and editable shortcuts (#408): (76f00a36)

## 0.1.63

- fix(chat): see-through breadcrumb without a band, and a sent image fits its frame (#407): (a9548693)
- feat(pocketd): follow-up tasks, and wakes that carry the report (#403): (5a97bea3)
- fix(pocketd): settle a delegated task after its queued prompt, and keep each wake's origin (#398): (783d8ddd)
- fix: find a handed-off worktree's project by its repo (#406): (0b926aef)
- feat(chat): a sent prompt reads Thinking… until the agent's turn shows (#405): (acdb7bf0)
- feat: show a Claude workflow's progress in the Inspector (#401): (f89a4087)
- Landing page demo plays three stories on its own, on any screen (#404): (3e8a34f4)
- feat(sidebar): dragged rows slide like tabs do (#400): (164fe01f)
- feat(pocketd): keep pocketd's state in state/pocketd.db (#397): (84d52ab9)
- fix: show a thread another desktop made under Threads (#396): (8a9f4f61)

## 0.1.62

- A delegated session that takes another turn works its task again (#394): (49bd1df3)
- feat: agents' worktrees leave the sidebar and clean up after themselves (#391): (8373ae88)
- fix: deliver each chat prompt once, or say why it wasn't (#392): (01131f01)
- feat(pocketd): steer a prompt into a running Antigravity turn (#390): (bfa3a2d5)
- feat(pocketd): nest Antigravity sub-agents' calls under their card until the turn ends (#389): (c8854308)
- fix: keep answered ACP questions in the chat; Antigravity account follow-ups (#393): (c19325df)
- Antigravity's account shows its Gemini usage in Settings (#386): (edfa18bc)
- fix(pocketd): match Antigravity's questions to live agy 1.5.16 (#388): (87d5d104)
- feat(pocketd): show Antigravity's invoke_subagent as a sub-agent card (#383): (3924dbb4)
- The Delegated panel stays inside the chat however many sessions it holds (#387): (6b64e71d)
- feat(pocketd): ask Antigravity's questions on the question card (#384): (96de089d)
- Closing a chat no longer shows its unsent text as an error (#385): (2d70f0e3)
- A prompt's images and files sit above its bubble, not inside it (#377): (6fed64e1)
- A terminal Claude whose reports go quiet still leaves working on its Stop hook (#376): (37c62b80)
- pocketd owns the project list, so iOS and the desktop list the same projects (#374): (27bbb349)
- A host project starts in a worktree, and a failed start frees the page (#373): (f6312ca4)
- Polling a PR costs 2 GraphQL points, not 33 (#372): (a179c8ea)
- An app a host update replaced relaunches onto the new version (#371): (ba1ff7a4)

## 0.1.61

- Chat keeps its whole conversation after a restart (#368): (2e97eb7a)
- A Claude ask a hook settles leaves Needs you, and the Inbox shows a delegated session whole (#370): (a4b40b09)
- PR link chips in chat open the link menu on right-click (#369): (ede9f5eb)
- Updating a Mac host replaces its Anywhere app, so pocketd restarts on the new version (#366): (bbd69ab1)
- Chat shows its account's usage with only one account signed in (#367): (aaedf7b8)
- Item writes find their search row by rowid, so the orchestrator flush keeps up (#364): (c4998e95)

## 0.1.60

- Sidebar shows folders you never added as threads, not phantom projects (#363): (62378b0d)
- Chat text gets a right-click menu and an "Add to chat" pill (#365): (e2d7f559)
- Only a real exit closes a session, so a busy Mac or a restart loses none (#360): (4afbf9ff)
- Merged-worktree banner puts Keep and Delete under its text (#361): (07089709)
- Signing in to an account no longer adds the home folder to the sidebar (#362): (841659e4)
- Desktop window activation keeps its Metal display link, avoiding a QuartzCore crash (#358): (2e4b29a4)
- Chat hides a model or effort switch and stops thinking after it (#357): (6460d722)
- Project groups stay on their machine, and hosts get Sessions (#354): (4353267a)
- Blog: move a Claude Code session to a remote server, conversation included (#352): (e3d05081)
- New session prompt attaches images and pastes them like chat (#349): (6bcf5c11)
- Phone composer stops clipping, launch shows the mascot, PRs look like GitHub (#347): (496bb9a9)
- Chat shows a prompt that starts with a command Claude doesn't know (#346): (0915725d)

## 0.1.59

- Model picker sets effort with an animated slider (#343): (ee4e20d2)
- Handoff sends less, and the host shows the chat and workspace at once (#342): (65772a44)
- Updating Anywhere shows the mascot beside the update's steps (#340): (1de4c725)
- Web: Anywhere alternatives pages (#335): (aab861e3)
- iOS app gets a darker, roomier look and says when a load fails or the Mac drops (#339): (43cc5d8b)
- Sent prompts show skills as the composer's pills (#338): (50749d7d)
- Sidebar no longer shows a "Drop to pin" box while dragging (#336): (3483fd11)

## 0.1.58

- Add favicon.ico and use absolute icon links on the site (#334): (6f4cdac0)
- Deleting a worktree cleans up its subagents' leftovers on every path (#332): (0a09fb9a)
- Deleting a worktree also deletes what its subagents left behind (#331): (f242f1dd)
- iOS hides worktrees made for delegated sessions (#333): (56055da1)
- Hand off a session to a connected host, code and conversation (#328): (044b3ceb)

## 0.1.57

- Done, Needs you and Failed show as a still dot grid (#330): (1ba34cd5)
- Timeline tick slides as you scroll, PR chip loses its chevron (#329): (5264557a)
- Pair site titles and schema with "coding agent workspace" (#327): (e0eec69f)
- Deleting a worktree no longer shows "no such terminal" (#326): (7135870f)
- Mention remote hosts in the README feature list (#324): (23ada1eb)
- A failed gh run keeps the PR on screen (#325): (684f37cb)
- Shorten the README to a short user-facing overview (#322): (6874bb54)
- Accounts whose token expired say so instead of showing blank usage (#323): (87d9efc4)
- Images pasted for a session on a remote host reach its agent (#320): (224a78b4)
- Pick a background image for the New session page and chats (#318): (2edfe489)
- Anywhere keeps all its files in ~/.anywhere (#317): (8cb9033d)
- Landing page has a Downloads section for macOS, Linux and Windows (#319): (d1399b6e)
- Switching hosts and back keeps the session you had selected (#316): (6723ba63)
- Claude chats can make Artifacts (#315): (b97ec28b)
- Site SEO fixes: clean internal links, RSS, docs JSON-LD, and the Windows download (#313): (7437dc90)
- Blog: Vibe Kanban alternative: a local Board for coding agents (#314): (39ced313)
- Windows release finds the WebView2 loader on Rust 1.100 (#311): (7cfc4c62)

## 0.1.56

- First launch greets you with a mascot that watches your cursor (#309): (d0ddca6d)
- Host projects' PRs show when the host's PATH has a relative entry (#308): (77502aee)

## 0.1.55

- PRs of a project on a remote host show on this Mac (#306): (94c776a5)
- Sub-agent rows stay one line and open their details in a docked panel (#305): (36bd4bf5)
- Chat shows the notes Claude writes between its steps (#304): (52b3a590)
- The Merge button and PR status chip drop their chevron while merging (#303): (c8ce7f10)
- Base branches show at once when a project is picked again (#302): (466d2690)
- Hosts can be renamed and given an icon (#301): (90cda387)

## 0.1.54

- Updating a host leaves the Anywhere app's pocketd there alone (#300): (81b7e7ef)

## 0.1.53

- A menu's button closes it on a second click; faster sidebar; reconnect after wifi loss and sleep (#299): (f7de4380)

## 0.1.52

- The chat box shows one button, and a send's second click doesn't stop (#298): (a73e009b)
- Agents keep running when pocketd upgrades, restarts or crashes (#297): (805182be)
- Closing a terminal no longer shows "no such terminal" (#296): (5a592264)
- Pull request panel folds smoothly, selects text, and clips long bodies (#295): (7e959618)

## 0.1.51

- The Pull request panel shows the whole PR (#291): (25bec15c)
- Blog index leads with the newest post, and posts read more easily (#294): (09beacd4)
- Chat folds delegated sessions' reports into one row (#293): (a35f4833)
- Blog: How to clean up the git worktrees your coding agents leave behind (#292): (da1804d7)
- Restart service isn't offered while pocketd upgrades in place (#290): (aed20e8e)
- Chat shows a background command launched before a steer (#288): (01c1ff0d)

## 0.1.50

- The sidebar shows one machine at a time as a space (#283): (017d90ca)
- Add blog with comparison and how-to posts (#286): (d1835a75)
- The sidebar and Settings ask for a GitHub star (#284): (62354fe3)
- Closing a session closes the sessions it delegated to (#282): (69543658)
- The site has search and social metadata, a sitemap and an FAQ (#281): (2347a870)

## 0.1.49

- README shows the app icon above the title (#280): (10c2178a)
- Redesign website and add product documentation (#279): (faf70082)
- Claude chats show the Tasks card (#278): (a24d5fb4)
- Deleting a worktree also deletes its just-renamed branch (#277): (9a509ac4)
- Naming moves off an account at its limit, as the session does (#275): (6558b6d7)
- The site has a privacy policy and a support page (#276): (b260a4f8)
- Rewrite the README and replace the hero screenshot. (#274): (4305ba81)

## 0.1.48

- A new chat starts its first turn within a second of Send (#272): (133225fc)
- Claude's task list shows as the Tasks card again (#273): (b6020b68)

## 0.1.47

- A chat delegates work to other sessions through a pocketd orchestrator over MCP (#268): (5f85116e)

## 0.1.46

- Settings picks a theme from eight presets or an imported file (#271): (528f97a6)
- The sidebar keeps room for a project's + and ⋯, and collapses when dragged too narrow (#269): (bb6a1abe)
- The PR card groups its checks, review and merge, and long threads fold (#270): (3e0c248a)
- Sessions under a project drag to a new order in the sidebar (#267): (b58d9c06)

## 0.1.45

- The chat's account chip hides the account email until clicked (#266): (ef450102)
- Team mode is removed: a chat no longer leads a team of workers (#265): (82f2ae61)

## 0.1.44

- Activity cards show the agent's logo instead of a coloured dot (#264): (758f9509)
- A sub-agent waiting on its own work no longer keeps a session Working (#263): (f7b1c5ce)

## 0.1.43

- /remote-control turns on Remote Control from a Claude chat (#261): (f31eddc1)
- Timeline clicks glide to the prompt and light its bubble (#260): (b1a9b947)
- Activity shows every session across projects by status (#253): (871a4adf)
- Add MIT license (#259): (7fb7e9f1)
- Model panel holds still while pointing at agents in its rail (#257): (eb97b006)
- Long command hints stay inside the slash menu (#255): (fb67065a)
- Installed agents stay pickable after a slow shell start (#254): (677ecc58)
- OpenCode 2 chats start and show sub-agent work under their call (#252): (b75ef729)
- Working spinner sweeps diagonally in its own colours (#251): (475daedb)
- Chat shows a prompt timeline to jump between prompts (#250): (aef626b2)
- Browser tabs pick page elements into the chat (#249): (cc6805ae)
- iOS line numbers stay put and the Changes tree scrolls from a row (#248): (b8ca6d4e)
- A chat keeps its messages after pocketd upgrades or restarts (#246): (6da0b79c)
- No-project sessions name their folder from the first prompt (#247): (6ed845b5)

## 0.1.42

- Anywhere uses the Curious mascot icon across platforms (#245): (cc4a6ab3)
- A chat's top tab opens its session in the terminal from a right-click (#244): (7d18bef7)
- New sessions start as a chat by default (#243): (ff25f451)
- Light Factory has a PRD, user stories, a prototype and seven plans (#242): (b2b5671d)

## 0.1.41

- Account moves no longer freeze a chat or bounce to a limited account (#233): (0f35e228)
- Composer styles markdown as you type and attaches dropped files as cards (#231): (6d1764f3)
- Files drop anywhere on a chat or the new session page (#230): (58a141be)
- OpenCode 2 lists its models in the model picker again (#229): (480f51e5)
- Dragged pane's drop overlay lines up with the pane it lands on (#228): (96da6833)

## 0.1.40

- Run Pi, Hermes, OpenCode, Cursor, Grok, omp, fx and Antigravity (#224): (ab8b779b)
- Large markdown files open without freezing the window (#226): (7219caa6)
- Chat links starting with ~ open the file in your home folder (#225): (26ff61c2)

## 0.1.39

- Sidebar lists only the worktrees Anywhere made or you imported (#223): (373d2525)

## 0.1.38

- Chat rows stay put when opened or shut (#221): (f0a18006)
- Sidebar, right panel and new panes glide open and shut (#220): (5cf84971)
- Chat shows /compact as it is sent and only the compacted line after (#219): (9fed96ce)

## 0.1.37

- Board starts from a composer and works like a Linear board (#217): (9781c060)
- Anywhere command adds, reads, edits and deletes Board tickets (#218): (36d1f49a)
- iPhone project rows show the iPad's worktree and folder icons (#215): (22048a63)
- Opening a chat on iPad no longer freezes the app (#216): (09d5ed14)
- Model picker is one panel with search, favorites and an effort list (#214): (9d3b2433)
- Sidebar turns to glass with the window below full opacity (#213): (8ba9fe29)
- Sidebar Sessions start agents in folders with no project (#212): (008f87e9)
- Chat column widens to use more of the window (#211): (e68b4593)
- Delete worktree confirmation opens without a full git read (#210): (968be14c)

## 0.1.36

- Board starts agent tasks and follows them through to review (#207): (347637de)
- Mobile plan lists the iPhone's two tabs (#209): (284a58c3)
- iPad chat follows the worktree, and phones can pick any access (#208): (7fb6ebf7)
- A new worktree no longer shows huge changes while it checks out (#206): (f37328d0)

## 0.1.35

- The iOS app is redesigned, with a new iPad sidebar (#205): (2e3ffcb5)
- Markdown tables keep clean corners on the glass window (#204): (049c1b46)
- Top bar opens the worktree in an app, and Explorer reveals in Finder (#203): (e700504c)
- Team workers nest and fold under their lead in the sidebar (#202): (d5c0f14c)
- Windows build compiles cc again (#201): (9eec1d0d)

## 0.1.34

- A chat can lead a team of agents that work in their own worktrees (#199): (d7478bdf)

## 0.1.33

- The iPhone app is easier to drive: sessions, files, diffs, GitHub, composer (#200): (97cfcb68)
- Chat shows a PR link as a chip that peeks the PR on hover (#198): (70372756)

## 0.1.32

- PR card shows its own merge while another worktree's composer is open (#197): (a667db73)
- Pull request panel gets a centered empty state and a Create PR split button (#196): (ada78123)
- Chat code blocks select text again (#195): (ed10644b)
- Chat shows Compacting… and Stop while the agent compacts (#194): (61aa48ce)

## 0.1.31

- Model picker lists each agent's own models and efforts in one pill (#193): (dba2123b)
- iOS release signs the archive with one stored Development certificate (#192): (7aeb82ae)
- Chat shows its goal as a pill in the composer that opens it (#191): (73c9998f)
- Dark menus and popovers are frosted glass (#190): (9a3753e6)

## 0.1.30

- Composer gets model, effort and access chips, and skill pills (#189): (39ff9a8e)
- Changes can compare a worktree with a branch, and pull requests get their own pill (#187): (d194ab16)
- Chat offers Scroll to bottom only once the agent is done (#186): (8f4c59f9)

## 0.1.29

- A prompt's selection holds while dragging over several lines (#185): (55e80be2)

## 0.1.28

- Closing the window keeps Anywhere running in the background (#181): (e4bbb0d7)
- Typing after clicking a chat reply goes to the composer (#182): (55f01bbc)
- CLI worktree sessions start and show like ones made in the app (#183): (87b39a18)

## 0.1.27

- Working sessions show a 3×3 gradient spinner instead of orange dots (#180): (3f7b4947)
- Vue, Svelte, Astro, SCSS and a dozen more languages are coloured (#179): (8e1543e3)

## 0.1.26

- Finished forks stop showing as running in the background tray (#178): (a716e0ea)
- Scripts and agents outside Anywhere run its sessions with `anywhere` (#176): (110917ba)

## 0.1.25

- A worktree's new name and branch decode in when the agent renames them (#171): (0d7dfd9a)
- A changed image shows as a picture in its diff (#169): (e9770efa)
- Chat stops freezing when macOS is slow to hand back a frame (gpui-kit 0.9.0) (#170): (995328a1)
- The top bar's + offers a shell, browser, chat or agent again (#168): (d47402a3)
- Enter confirms a delete sheet (#165): (1b0710b2)
- The desktop app says Anywhere instead of Pocket in its labels (#164): (c9ad6892)

## 0.1.24

- Chat scroll stops redrawing the whole window every frame (gpui-kit 0.8.1) (#162): (bf14bc58)
- Branch search leads with the exact match, and picking a branch waits for Enter (#163): (409f08a6)
- Mermaid diagrams draw emoji instead of placeholder boxes (#161): (ec04e86f)
- The sidebar is darker than the chat beside it (#159): (175228be)

## 0.1.23

- The hitch log tells slow drawing from display pacing, and who asked for each redraw (#160): (ecd356f7)

## 0.1.22

- The app logs what led to a chat scroll hitch (#158): (5bd4ea9c)

## 0.1.21

- A markdown preview shows the images it links beside it (#157): (b2a8dedf)
- A streaming chat reply no longer stutters on its inline code (#155): (9a8752c9)
- Send, Add to chat and Mention in Chat reach an agent its chat drives (#156): (95c433da)
- The pane top bar no longer shows a context ring (#154): (95512f1d)

## 0.1.20

- Chat scroll keeps up with the finger and no longer jumps (#153): (25b21b3f)
- Panes get a top bar of tabs, slim heads and drag-to-move (#152): (25455d67)
- Automations group into Active and Paused, and set up runs from a session-style composer (#151): (af8c72f9)
- Mermaid diagrams zoom around the pointer below 100% too (#150): (bc0e846a)

## 0.1.19

- Mermaid diagrams zoom from a corner HUD and open in their own window, as markdown-preview's (#146): (834ece84)
- Scrolling back through a chat no longer re-parses its messages (#148): (3117fdf1)
- A reconnect drops chat items its page no longer covers (#147): (a878ffd1)
- A long inline code span fills each line before it wraps (#145): (e03d65f8)
- Mermaid diagrams show in chat, with pan, zoom and a Preview/Source switch (#144): (4dcbd00a)

## 0.1.18

- The agent map scrolls to its top agents (#142): (f2d17f51)
- Selecting in a table cell selects only that cell (#141): (ddfeed2e)

## 0.1.17

- A session ends its turn after a sub-agent Claude resumed has finished (#140): (e09f1e4f)
- A slash command sent mid-turn stays until the turn ends (#139): (787d37d2)
- Anywhere gets a new app icon (#138): (7a7c1c1c)
- The agents chip closes the agent map it opened (#135): (b8d3cbee)

## 0.1.16

- Typing with nothing focused goes to the chat composer (#137): (5f933b4d)

## 0.1.15

- Native iOS app (#132): (729212ce)
- An agent that switches account at its limit continues its turn there (#131): (32f08866)
- A sub-agent Claude resumes shows in the background tray again (#130): (f3cacd72)

## 0.1.14

- Chat command rows say what they do and open onto the command and output (#129): (8a5c74a)
- Spinners step a spoke at a time instead of redrawing every frame (#128): (d1168fd)
- An answered question opens onto its answers (#125): (88d80f0)
- The new session composer lists the project's skills under / (#124): (f4f5622)
- Chat code blocks select and scroll sideways (#123): (af098b7)
- Markdown table columns stop clipping a file chip (#122): (a478709)
- Project settings lead with the project's icon and group its settings (#121): (1b59160)

## 0.1.13

- Sidebar rows pin only from their menu (#120): (bb6cc02)
- A chat switches account by hand or at a limit, and a project picks its own (#119): (a42641f)
- Chat glides a sent prompt a quarter down, under the end of what came before (#118): (4b48b1b)
- Chat stops blanking while a reply streams under a held prompt (#117): (1514695)

## 0.1.12

- Spinners turn in even steps and the chat follows its height at once (#116): (05ca0f9)
- Chat shows a session's prompt at once when it starts in a Local (#115): (34c4dcc)
- Chat keeps a sent prompt steady when a row under it closes (#114): (4904516)
- The sidebar lists each project's worktrees as they land at launch (#113): (5c94c52)
- Changes and the graph compare a branch with the branch it was created from (#112): (effeead)

## 0.1.11

- A new worktree runs the repo's setup when the project settings name none (#111): (bb3fd16)
- Chat maps the sub-agents an agent spawns, for Claude and Codex (#110): (fc2a49a)
- Chat picks the agent's MCP servers with /mcp and signs in to them (#109): (286ccfe)
- Chat shows a steer Claude hasn't read yet, with Send now (#107): (e84975b)
- Settings sits at the sidebar's foot and dark glass opacity is adjustable (#108): (ebfae26)
- Chat highlights every skill a prompt names (#106): (499ec2d)

## 0.1.10

- Chat handles steers, stops, sub-agents and background work as Claude does (#105): (ffdfd52)
- Chat keeps Claude's text in view when its fold is shut (#103): (6c95e9e)
- Chat no longer flashes the previous prompt over a message just sent (#104): (4b2b762)
- Chat shows what Claude writes between commands in full (#102): (97d4668)
- Chat shows a sent message at once and keeps it steady when the agent echoes it (#101): (afc9878)
- Composer takes files dropped anywhere on its box and copied files pasted into it (#100): (190bcec)
- Release retries stapling when Apple's ticket lookup drops (#99): (51a8754)

## 0.1.9

- Chat streams its text and stays live while sub-agents work in the background (#98): (b7372b3)
- Chat's pinned prompt is a one-line capsule that opens into a card (#97): (cb68a57)
- Chat ends the turn of a command Claude runs itself, like /goal clear (#96): (a399691)

## 0.1.8

- Chat stream keeps background chats current, holds a scroll up, and clears on send (#93): (5301cb7)
- A new worktree reuses the main checkout's build and third_party (#92): (65e6a1e)
- Chat sends a message typed mid-turn into the turn, as the CLI does (#91): (28d1a07)
- A chat table too wide to fit sits in a frame and keeps its scrollbar showing (#95): (9822711)
- Chat pins the prompt being answered as a floating card, as VS Code does (#94): (8c54d4f)
- Settings segmented controls take a click when another one sits above them (#90): (895b60a)
- Chat asks a question on a card, with Skip (#89): (86a6b74)
- Chat grows a double-click selection word by word as it drags, and a prompt's text is selectable (#88): (47dd990)
- Chat shows a prompt Claude took mid-turn, so its send stops reading Sending… (#87): (0779666)
- The / list opens for a slash past the draft's start (#86): (84e1b82)
- A long paste scrolls the composer to its end (#85): (71c66bc)

## 0.1.7

- Chat ends a background task the agent stopped (#84): (d827cc1)
- Chat ends a background agent whose notification comes mid-turn (#83): (2a2f662)
- Renaming a Worktree or Local renames its Claude conversations too (#82): (8e76a2b)

## 0.1.6

- Experimental chat for Claude Code and Codex: New chat in a tab's + menu, or Settings › Agents › Start as a chat for new sessions (#80): (d7c9adc)
- Desktop releases on Linux and Windows, started from a Release workflow (#79): (312b948)
- Terminal banner drops "Resumed" and gets a close button (#77): (95b9900)
- Terminal paints text that vanishes into its background white or black (#75): (bd7e33e)
- Dock badge shows the bell's count, asking macOS for the Badge permission (#74): (fea2562)
- Pinned row rename shows its text as you type, and its name stays while hovered (#73): (7ec6388)
- Terminal shows a pointing hand over a link a click would open (#72): (aad3dc0)
- Needs you and Done show a haloed dot, and a Done row's name stands out until viewed (#71): (870c69f)
- Inputs take dropped files, and the composer attaches dropped images (#70): (9e17d35)

## 0.1.5

- Agents you start in a terminal keep their account and don't resume on restart (#69): (74f174d)
- Sidebar loads every project's pull requests in the background (#68): (01a7337)
- CI builds Anywhere Dev.app on every push to main (#67): (e64e99a)
- Projects drop the default Local and open the composer on an idle main checkout (#66): (6656cad)
- Group rename shows its text as you type, and group heads pick an emoji (#65): (c9c3ac2)
- Repo scripts get ANYWHERE_* paths and fall back to .anywhere/setup.sh and teardown.sh (#64): (4b17080)

## 0.1.4

- Changelog draft lists commits with their hash: (5bc0c0c)
- New session composer picks the project and keeps what you typed (#63): (a2a640d)
- Changes badge no longer has a black ring in dark mode (#62): (de7c092)
- Sidebar filters, groups and pins projects, and clones from a URL in its own dialog (#61): (8e5fe7a)
- Terminal shows dim text dim (#60): (70f6f27)
- Projects read setup and teardown from .anywhere/config.json in the repo (#59): (e0ad6a6)

## 0.1.3

- Run projects on remote hosts (Mac, Linux, Windows) over SSH; add, connect, retry and remove hosts in Settings, and sign in once with a password
- Use several Claude Code and Codex accounts per machine, picked per session; each project's pull requests and terminals use its own gh account
- Set each agent's label and launch args, fork sessions, and run shell-defined agent commands
- Answer Claude's questions and permission asks from the notch
- Follow a pull request in Changes: a PR card folds to its verdict, and the agent fixes failing checks
- Show a worktree's changes in the pane strip and the changes count on the git rail icon
- Start sessions from a main-area page; the new-session picker offers a new Worktree or a new Local
- Open a project's Local home from its +, rename a Local and add more beside it
- Add a project with only a name, icon and the two scripts; worktrees default to `~/.anywhere/worktrees`
- Give projects custom icons, emoji or image
- Add a file to a chat from a searchable session panel, also from markdown
- Render markdown previews like pluk-inc/markdown-preview
- Colour Explorer files and folders by git status, and add a right-click menu to the file tree
- Right-click a terminal to copy, paste, clear, close or kill it
- Paste images into the Local home prompt, with one composer for both prompts
- Pick a notification sound from a list, or add your own
- Zoom the whole window with ⌘= ⌘- ⌘0
- Take icons from Lucide, with their own Sessions and Explorer icons on the right rail
- Show a hover card on sidebar rows, with a working sweep and a PR-state icon
- Draw a dot field behind the prompt pages; slide toggles and unfold projects and the PR card into place
- Name new worktrees from petname, skipping origin's branches
- Name every Claude session from its first prompt, always in English
- Count commits to push against origin/main, not a stale local main
- Keep the view where it is when a new worktree's terminal arrives in another workspace
- Forget worktrees deleted outside the app
- Close a terminal's tab on any exit except a failed setup
- Let Claude Code open links on click in terminals
- Focus a pane on its first click
- Fall back to a login shell that runs when the configured one isn't installed
- Keep a pasted portrait image inside its thumbnail
- Scroll the Explorer smoothly and fill it at once on a project or worktree switch
- Stop the PR card showing a check as fixing once its rerun passes, and dim a merge button that can't merge
- Fix the PR card's callout spacing and wrapping in a narrow panel
- Answer Claude's question from text typed in the notch instead of rejecting it
- Remove the faint box inside the composer in dark mode

## 0.1.2

- Pick a session's model and permission mode beside its agent; a project remembers the permission it last used
- Empty the project sidebar down to projects, and spin working agents and running automations in orange
- Move Sessions, Explorer and Changes to a right-hand panel behind an icon rail, toggled by `⌘\`
- Start an agent from an empty pane, with the agent picker, starter tasks and a Terminal link
- Rebuild Settings on the dark design, with every section wired up
- Add automations: scheduled agent runs with a list, runs feed and editor
- Rework the new-session sheet around a checkout picker, branch search and PR link
- Resize the Changes graph by dragging its top edge, remembered across launches
- Confirm quitting with the native alert
- Show sidebar status on the left of each project and worktree
- Open the session when an inbox row is clicked
- Count failed and done sessions in the Dock badge
- Read Claude's status from its own reports, more reliably than hooks
- Wait for an outdated service to update, then offer a restart
- Stop opening then closing a panel from the rail from zooming the window
- Recover pocketd's socket when its file is removed
- Show the app icon in prompts on macOS 26
- Bind a prompt-launched Codex session to its own thread
- Redraw less: cap the working spinner at 10 fps
- Make the file preview glass like the other panes
- Switch tabs with ⌘1–9; jump to sessions with ⌃1–9
- Let ⌘↵ submit text fields; open the inbox's session only from the inbox
- Start Mac sessions with the agent's own permission settings
- Keep the dark glass window translucent behind modals
- Slim the sidebar's project and worktree rows to Apple Notes' type
- Count the worktree's sessions on the Sessions tab
- Halve the release DMG: 81 MB to 40 MB
- Insert a newline on cmd-enter and shift-enter in the terminal, no setup needed

## 0.1.0

The first release of Anywhere: run Claude Code and Codex sessions on your Mac, and follow them from your phone.

- Projects and worktrees in one sidebar: add any folder, open branches and PRs as worktrees, name sessions from their prompt.
- Terminals in your login shell, with tabs, splits, mouse support and image paste.
- Agent sessions that show when they're working or need you, with banners, sounds and a Dock badge. Allow or deny permissions from the Mac or the phone.
- Changes, diffs, a commit graph, file preview and editing, and a built-in browser per worktree.
- The background service keeps terminals running when the window is closed, and updates in place without interrupting them.
- Updates arrive automatically. "Restart to update" installs them.
