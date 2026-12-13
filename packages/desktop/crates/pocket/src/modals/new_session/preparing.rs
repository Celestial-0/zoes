use crate::desktop::Desktop;
use agents::setup::{Phase, Preparation, Setup, State, Step};
use gpui_kit::*;
use serde_json::json;

impl Desktop {
    pub(crate) fn draft_preparation<'a>(&'a self, cx: &'a App) -> Option<&'a Preparation> {
        let f = self.new_form.read(cx);
        let id = self.aside.merges.id_of(f.project()?);
        f.preparations.iter().find(|p| p.project == id && p.machine == f.machine)
    }

    pub(crate) fn setup_project(&mut self, copy: bool, window: &mut Window, cx: &mut Context<Self>) {
        let f = self.new_form.read(cx);
        let Some(source) = f.project().map(str::to_string) else { return };
        let project = self.aside.merges.id_of(&source).to_string();
        let machine = f.machine.clone();
        let host = Some(machine.as_str()).filter(|m| !m.is_empty());
        if let Some(checkout) = project::start::checkout(self.aside.merges.checkouts(&source), host).map(str::to_string) {
            self.new_form.update(cx, |f, cx| {
                if let Some(p) = f.preparations.iter_mut().find(|p| p.project == project && p.machine == machine) {
                    p.phase = Phase::Ready(checkout.clone());
                }
                cx.notify();
            });
            return self.read_draft_repo(checkout, window, cx);
        }
        if self.draft_preparation(cx).is_some_and(|p| matches!(p.phase, Phase::Running | Phase::Github(_))) {
            return;
        }
        let origin = self.store.origins.get(&source).or_else(|| self.aside.merges.checkouts(&source).iter().find_map(|c| self.store.origins.get(c))).cloned();
        let Some(origin) = origin else { return };
        let name = origin.trim_end_matches('/').trim_end_matches(".git").rsplit(['/', ':']).next().unwrap_or("repository");
        let typed = f.setup_path.read(cx).value().trim().to_string();
        let path = if typed.is_empty() { format!("~/code/{name}") } else { typed };
        let request = agents::request_id();
        let tagged = if machine.is_empty() { request.clone() } else { hosts::session::tag(&machine, &request) };
        let branch = f.draft.base_branch();
        let direct = self.fleet.cloud.reads.contains_key(&machine);
        let copy = !direct && (copy || self.store.project_copies.get(&project).is_some_and(|m| m.contains(&machine)));
        let preparation = Preparation {
            project: project.clone(),
            machine: machine.clone(),
            origin: origin.clone(),
            path: path.clone(),
            branch: branch.clone(),
            request: tagged.clone(),
            copy,
            upload: 0,
            phase: Phase::Running,
            steps: if copy {
                vec![(Step::Unpack, State::Waiting, None)]
            } else {
                vec![(Step::Connect, State::Waiting, None), (Step::Clone, State::Waiting, None), (Step::Checkout, State::Waiting, None)]
            },
        };
        self.new_form.update(cx, |f, cx| {
            f.preparations.retain(|p| p.project != project || p.machine != machine);
            f.preparations.push(preparation);
            cx.notify();
        });
        if !project::start::safe_origin(&origin) {
            return self.setup_copy_failed(&tagged, "The remote has a login in its address; remove it and try again".into(), cx);
        }
        if !self.agents.setup_hosts.contains(&machine) {
            return self.setup_copy_failed(&tagged, "Update Zoes on this machine to set up a project".into(), cx);
        }
        if copy {
            self.store.project_copies.entry(project).or_default().insert(machine.clone());
            self.save_soon(cx);
            let local = project::start::checkout(self.aside.merges.checkouts(&source), None)
                .or_else(|| hosts::split(&source).0.is_none().then_some(source.as_str()))
                .map(str::to_string);
            let Some(local) = local else {
                return self.setup_copy_failed(&tagged, "This Mac doesn't have this repository".into(), cx);
            };
            self.copy_setup(local, machine, tagged, cx);
        } else if !self.outbox.project_setup(&machine, &request, &origin, &path, &branch, None) {
            self.setup_copy_failed(&tagged, "The machine disconnected".into(), cx);
        }
        cx.notify();
    }

    fn setup_copy_failed(&mut self, request: &str, reason: String, cx: &mut Context<Self>) {
        let failed = self.new_form.update(cx, |f, cx| {
            let p = f.preparations.iter_mut().find(|p| p.request == request)?;
            p.phase = Phase::Failed(reason);
            let failed = p.clone();
            cx.notify();
            Some(failed)
        });
        if let Some(p) = failed {
            self.clear_setup_bundle(&p, cx);
        }
    }

    fn copy_setup(&mut self, local: String, machine: String, request: String, cx: &mut Context<Self>) {
        let id = hosts::session::untag(&request).1.to_string();
        let make = cx.background_executor().spawn(async move {
            let source = handoff::Local { home: crate::modals::form::home(), shared: crate::modals::form::shared(), var: |n| std::env::var(n).ok() };
            handoff::pack::history(&source, &local, &id)
        });
        cx.spawn(async move |this, cx| {
            let (branch, bundle) = match make.await {
                Ok(packed) => packed,
                Err(reason) => {
                    _ = this.update(cx, |d, cx| d.setup_copy_failed(&request, reason, cx));
                    return;
                }
            };
            let active = this
                .update(cx, |d, cx| {
                    d.new_form.update(cx, |f, cx| {
                        let Some(p) = f.preparations.iter_mut().find(|p| p.request == request && p.phase == Phase::Running) else { return false };
                        p.upload = 1;
                        cx.notify();
                        true
                    })
                })
                .unwrap_or(false);
            if !active {
                return;
            }
            let id = hosts::session::untag(&request).1.to_string();
            let target = hosts::remote::connected(&machine);
            let send = cx.background_executor().spawn(async move {
                let target = target.ok_or_else(|| "The machine disconnected".to_string())?;
                let dir = format!("{}/handoff", target.shared_dir().map_err(|e| e.to_string())?);
                target.mkdir(&dir, true).map_err(|e| e.to_string())?;
                let file = format!("{dir}/{id}.setup.bundle");
                if let Err(error) = handoff::prepare::write_in_pieces(target.as_ref(), &file, &bundle, 4 << 20) {
                    _ = target.remove(&file, false);
                    return Err(error);
                }
                Ok::<_, String>(file)
            });
            let sent = send.await;
            _ = this.update(cx, |d, cx| match sent {
                Ok(file) => {
                    let p = d.new_form.update(cx, |f, cx| {
                        let p = f.preparations.iter_mut().find(|p| p.request == request && p.phase == Phase::Running)?;
                        p.upload = 2;
                        p.branch = branch;
                        cx.notify();
                        Some(p.clone())
                    });
                    if let Some(p) = p {
                        let id = hosts::session::untag(&p.request).1;
                        if !d.outbox.project_setup(&p.machine, id, &p.origin, &p.path, &p.branch, Some(&file)) {
                            d.setup_copy_failed(&request, "The machine disconnected".into(), cx);
                        }
                    }
                }
                Err(reason) => d.setup_copy_failed(&request, reason, cx),
            });
        })
        .detach();
    }

    pub(crate) fn on_project_setup(&mut self, event: Setup, window: &mut Window, cx: &mut Context<Self>) {
        let finished = self.new_form.update(cx, |f, cx| {
            let p = f.preparations.iter_mut().find_map(|p| p.apply(&event).then_some(p))?;
            let done = (p.phase != Phase::Running).then(|| p.clone());
            cx.notify();
            done
        });
        if let Some(p) = &finished {
            self.clear_setup_bundle(p, cx);
        }
        if let Some(p) = finished
            && let Phase::Ready(path) = &p.phase
        {
            self.store.add(path);
            self.store.origins.insert(path.clone(), p.origin);
            if let Setup::Done { project_id, .. } = &event {
                self.store.ids.insert(path.clone(), project_id.clone());
            }
            self.refresh_merges(cx);
            let f = self.new_form.read(cx);
            if f.machine == p.machine && f.project().is_some_and(|r| self.aside.merges.id_of(r) == p.project) {
                self.read_draft_repo(path.clone(), window, cx);
            }
            self.refresh_git(cx);
            self.save_soon(cx);
        }
        cx.notify();
    }

    fn clear_setup_bundle(&self, p: &Preparation, cx: &App) {
        if !p.copy {
            return;
        }
        let target = hosts::remote::connected(&p.machine);
        let id = hosts::session::untag(&p.request).1.to_string();
        cx.background_executor()
            .spawn(async move {
                if let Some(target) = target
                    && let Ok(shared) = target.shared_dir()
                {
                    _ = target.remove(&format!("{shared}/handoff/{id}.setup.bundle"), false);
                }
            })
            .detach();
    }

    pub(crate) fn setup_github(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.draft_preparation(cx).cloned() else { return };
        let host = self.fleet.hosts.list.iter().find(|h| h.id == p.machine).cloned();
        if !p.machine.is_empty() && host.is_none() {
            return;
        }
        let home = if p.machine.is_empty() { crate::modals::form::home() } else { self.host_agents.home_of(&format!("//{}/", p.machine)) };
        let task = cx.background_executor().spawn(async move {
            let endpoint = host.map_or_else(daemon::Endpoint::own, |h| h.endpoint());
            daemon::request_to(&endpoint, &hosts::session::spawn_op(&home, &["gh".into(), "auth".into(), "login".into()]), std::time::Duration::from_secs(15))
        });
        self.new_form.update(cx, |f, cx| {
            if let Some(found) = f.preparations.iter_mut().find(|v| v.request == p.request) {
                found.phase = Phase::Github(None);
            }
            cx.notify();
        });
        cx.spawn_in(window, async move |this, cx| {
            let reply = task.await;
            _ = this.update_in(cx, |d, window, cx| match reply {
                Ok(m) if m.ev == "spawned" => {
                    let id = if p.machine.is_empty() { m.id } else { hosts::session::tag(&p.machine, &m.id) };
                    let active = d.new_form.update(cx, |f, cx| {
                        let Some(found) = f.preparations.iter_mut().find(|v| v.request == p.request && v.phase == Phase::Github(None)) else { return false };
                        found.phase = Phase::Github(Some(id.clone()));
                        cx.notify();
                        true
                    });
                    if !active {
                        d.daemon.send(json!({"op": "close", "id": id}));
                        return;
                    }
                    d.daemon.send(json!({"op": "list"}));
                    d.new_form.update(cx, |f, cx| f.set_shown(false, cx));
                    d.adopt_terminal(id, p.project, workspace::Place::Pane(None), crate::terminals::Activation::Select, window, cx);
                }
                Ok(m) => d.setup_copy_failed(&p.request, m.error, cx),
                Err(e) => d.setup_copy_failed(&p.request, e, cx),
            });
        })
        .detach();
    }

    pub(crate) fn cancel_setup_github(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.draft_preparation(cx).cloned() else { return };
        if let Phase::Github(Some(id)) = p.phase {
            self.daemon.send(json!({"op": "close", "id": id}));
        }
        self.new_form.update(cx, |f, cx| {
            if let Some(p) = f.preparations.iter_mut().find(|v| v.request == p.request) {
                p.phase = Phase::NoAccess;
            }
            cx.notify();
        });
    }

    pub(crate) fn setup_github_ended(&mut self, id: &str, code: i32, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.new_form.update(cx, |f, _| f.github.remove(id)) {
            if code == 0 {
                let group = self.aside.merges.id_of(&project).to_string();
                if let Some(copies) = self.store.project_copies.get_mut(&group) {
                    copies.remove(hosts::split(&project).0.unwrap_or_default());
                }
                self.save_soon(cx);
            }
            return;
        }

        let found = self.new_form.update(cx, |f, cx| {
            let p = f.preparations.iter_mut().find(|p| p.phase == Phase::Github(Some(id.into())))?;
            p.phase = if code == 0 { Phase::Failed(String::new()) } else { Phase::NoAccess };
            let (project, machine) = (p.project.clone(), p.machine.clone());
            cx.notify();
            Some((project, machine))
        });
        if let Some((project, machine)) = found {
            self.new_form.update(cx, |f, cx| {
                f.set_shown(true, cx);
                f.machine = machine;
            });
            self.read_draft_repo(project.clone(), window, cx);
            if code == 0 {
                let id = self.aside.merges.id_of(&project).to_string();
                let machine = self.new_form.read(cx).machine.clone();
                if let Some(copies) = self.store.project_copies.get_mut(&id) {
                    copies.remove(&machine);
                }
                self.setup_project(false, window, cx);
            }
        }
    }

    pub(crate) fn sign_in_copied(&mut self, project: String, window: &mut Window, cx: &mut Context<Self>) {
        let host = hosts::split(&project).0.map(str::to_string);
        let reach = host.as_ref().and_then(|id| self.fleet.hosts.list.iter().find(|h| &h.id == id)).cloned();
        if host.is_some() && reach.is_none() {
            return;
        }
        let cwd = hosts::split(&project).1.to_string();
        let task = cx.background_executor().spawn(async move {
            let endpoint = reach.map_or_else(daemon::Endpoint::own, |h| h.endpoint());
            daemon::request_to(&endpoint, &hosts::session::spawn_op(&cwd, &["gh".into(), "auth".into(), "login".into()]), std::time::Duration::from_secs(15))
        });
        cx.spawn_in(window, async move |this, cx| {
            let reply = task.await;
            _ = this.update_in(cx, |d, window, cx| match reply {
                Ok(m) if m.ev == "spawned" => {
                    let id = host.as_deref().map_or_else(|| m.id.clone(), |h| hosts::session::tag(h, &m.id));
                    d.new_form.update(cx, |f, _| {
                        f.github.insert(id.clone(), project.clone());
                    });
                    d.daemon.send(json!({"op": "list"}));
                    d.adopt(id, project, workspace::Place::Pane(None), window, cx);
                }
                Ok(m) => d.fail(m.error, cx),
                Err(e) => d.fail(e, cx),
            });
        })
        .detach();
    }

    pub(super) fn draft_sign_in_sheet(&self, cx: &mut Context<Self>) -> Option<Div> {
        let host = Some(self.new_form.read(cx).machine.clone()).filter(|m| !m.is_empty());
        let provider = self.new_form_pick(cx).provider;
        let sign_in = self.accounts.signins.iter().find(|s| s.on(&host, &provider))?;
        let side = self.sign_in_side(sign_in, cx);
        let name = self.machine_name(&host);
        Some(self.settings.update(cx, |s, cx| s.composer_sign_in(&host, &name, &side, cx)))
    }

    pub(crate) fn sign_in_draft_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let machine = self.new_form.read(cx).machine.clone();
        if self.fleet.cloud.reads.contains_key(&machine) {
            return;
        }
        let host = (!machine.is_empty()).then_some(machine);
        let provider = self.new_form_pick(cx).provider;
        let key = crate::fleet::onboard::sign_in_key(host.clone(), &provider, self.accounts.list(&host));
        self.sign_in_account(key, window, cx);
    }
}
