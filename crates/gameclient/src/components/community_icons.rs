//! `CCommunityIcons` (`components/community_icons.{h,cpp}`): the community
//! icons of the server browser, loaded from `communityicons/*.png` and
//! downloaded when the DDNet info lists a new or changed icon.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use renet_engine::http::{HttpLog, HttpRequest, Timeout};
use renet_engine::jobs::{Job, JobCore, JobState};
use renet_engine::serverinfo::MAX_COMMUNITY_ID_LENGTH;
use renet_engine::storage::{IOFLAG_READ, Storage, TYPE_ALL, TYPE_SAVE};
use renet_graphics::{ColorRgba, Graphics, QuadItem, TextureHandle};
use renet_image::{ImageFormat, ImageInfo};
use renet_ui::UiRect;

use crate::component::Ctx;

/// `CCommunityIcon`.
#[derive(Clone, Debug)]
pub struct CommunityIcon {
    community_id: String,
    sha256: [u8; 32],
    org_texture: TextureHandle,
    grey_texture: TextureHandle,
}

/// What a load job produced.
#[derive(Default)]
struct LoadResult {
    success: bool,
    image_info: Option<ImageInfo>,
    image_info_grayscale: Option<ImageInfo>,
    sha256: [u8; 32],
}

/// `CCommunityIconLoadJob`.
struct CommunityIconLoadJob {
    core: JobCore,
    storage: Arc<Storage>,
    community_id: String,
    path: String,
    storage_type: i32,
    result: Mutex<LoadResult>,
}

impl CommunityIconLoadJob {
    fn new(storage: Arc<Storage>, community_id: &str, storage_type: i32) -> Self {
        let job = CommunityIconLoadJob {
            core: JobCore::new(),
            storage,
            community_id: renet_engine::strutil::copy_trunc_str(
                community_id,
                MAX_COMMUNITY_ID_LENGTH,
            ),
            path: format!("communityicons/{community_id}.png"),
            storage_type,
            result: Mutex::new(LoadResult::default()),
        };
        job.core.set_abortable(true);
        job
    }
}

impl Job for CommunityIconLoadJob {
    fn core(&self) -> &JobCore {
        &self.core
    }

    fn run(&self) {
        let r = load_file(&self.storage, &self.path, self.storage_type);
        let mut res = self.result.lock().unwrap();
        if let Some((info, grey, sha256)) = r {
            res.success = true;
            res.image_info = Some(info);
            res.image_info_grayscale = Some(grey);
            res.sha256 = sha256;
        }
    }
}

/// `CCommunityIconDownloadJob`.
struct CommunityIconDownloadJob {
    community_id: String,
    http_request: Arc<HttpRequest>,
}

/// `LoadFile`.
fn load_file(
    storage: &Storage,
    path: &str,
    dir_type: i32,
) -> Option<(ImageInfo, ImageInfo, [u8; 32])> {
    let file = storage
        .open_file(path, IOFLAG_READ, dir_type)
        .map(|(f, _)| f);
    let Ok(loaded) = renet_image::png::load_png_file(file, path) else {
        log::error!(target: "menus/browser", "Failed to load community icon from '{path}'");
        return None;
    };
    let info = loaded.image;
    if info.format != ImageFormat::Rgba {
        log::error!(
            target: "menus/browser",
            "Failed to load community icon from '{path}': must be an RGBA image"
        );
        return None;
    }
    let Some((sha256, _)) = storage.calculate_hashes(path, dir_type) else {
        log::error!(
            target: "menus/browser",
            "Failed to load community icon from '{path}': could not calculate hash"
        );
        return None;
    };
    let mut grey = info.clone();
    renet_image::manipulation::convert_to_grayscale(&mut grey);
    Some((info, grey, sha256))
}

/// `CCommunityIcons`.
#[derive(Default)]
pub struct CommunityIcons {
    community_icons: Vec<CommunityIcon>,
    load_jobs: VecDeque<Arc<CommunityIconLoadJob>>,
    download_jobs: VecDeque<CommunityIconDownloadJob>,
    info_sha256: Option<[u8; 32]>,
}

impl CommunityIcons {
    /// `Find`.
    pub fn find(&self, community_id: &str) -> Option<&CommunityIcon> {
        self.community_icons
            .iter()
            .find(|i| i.community_id == community_id)
    }

    /// `LoadFinish`.
    fn load_finish(
        &mut self,
        gfx: &mut Graphics,
        community_id: &str,
        info: ImageInfo,
        info_grayscale: ImageInfo,
        sha256: [u8; 32],
    ) {
        let icon = CommunityIcon {
            community_id: community_id.to_owned(),
            sha256,
            org_texture: gfx.load_texture_raw_move(info, 0, Some(community_id)),
            grey_texture: gfx.load_texture_raw_move(info_grayscale, 0, Some(community_id)),
        };

        if let Some(existing) = self
            .community_icons
            .iter_mut()
            .find(|i| i.community_id == community_id)
        {
            gfx.unload_texture(&mut existing.org_texture);
            gfx.unload_texture(&mut existing.grey_texture);
            *existing = icon;
        } else {
            self.community_icons.push(icon);
        }

        log::trace!(target: "menus/browser", "Loaded community icon '{community_id}'");
    }

    /// `Render`.
    pub fn render(gfx: &mut Graphics, icon: &CommunityIcon, rect: UiRect, active: bool) {
        let rect = rect.v_margin(rect.w / 2.0 - rect.h);

        gfx.wrap_clamp();
        gfx.texture_set(if active {
            icon.org_texture
        } else {
            icon.grey_texture
        });
        gfx.quads_begin();
        gfx.set_color(ColorRgba::new(
            1.0,
            1.0,
            1.0,
            if active { 1.0 } else { 0.5 },
        ));
        gfx.quads_draw_tl(&[QuadItem::new(rect.x, rect.y, rect.w, rect.h)]);
        gfx.quads_end();
        gfx.wrap_normal();
    }

    /// `Load`.
    pub fn load(&mut self, ctx: &mut Ctx<'_>) {
        self.community_icons.clear();
        let storage = ctx.client.storage.clone();
        let mut found = Vec::new();
        storage.list_directory(TYPE_ALL, "communityicons", &mut |name, is_dir, dir_type| {
            // `FileScan`
            const EXTENSION: &str = ".png";
            if is_dir
                || !name.ends_with(EXTENSION)
                || name.len() - EXTENSION.len() >= MAX_COMMUNITY_ID_LENGTH
            {
                return false;
            }
            found.push((name[..name.len() - EXTENSION.len()].to_owned(), dir_type));
            false
        });
        for (community_id, dir_type) in found {
            let job = Arc::new(CommunityIconLoadJob::new(
                storage.clone(),
                &community_id,
                dir_type,
            ));
            ctx.client.jobs().add(job.clone());
            self.load_jobs.push_back(job);
        }
    }

    /// `Shutdown`.
    pub fn shutdown(&mut self) {
        self.load_jobs.clear();
        self.download_jobs.clear();
    }

    /// `Update`.
    pub fn update(&mut self, ctx: &mut Ctx<'_>, gfx: &mut Graphics) {
        // Update load jobs (icon is loaded from existing file)
        if let Some(job) = self.load_jobs.front().cloned() {
            if job.core.done() {
                if job.core.state() == JobState::Done {
                    let mut res = job.result.lock().unwrap();
                    if res.success
                        && let (Some(info), Some(grey)) =
                            (res.image_info.take(), res.image_info_grayscale.take())
                    {
                        let sha256 = res.sha256;
                        drop(res);
                        self.load_finish(gfx, &job.community_id, info, grey, sha256);
                    }
                }
                self.load_jobs.pop_front();
            }

            // Don't start download jobs until all load jobs are done
            if !self.load_jobs.is_empty() {
                return;
            }
        }

        // Update download jobs (icon is downloaded and loaded from new file)
        if let Some(job) = self.download_jobs.front() {
            if job.http_request.done() {
                if job.http_request.state() == renet_engine::http::HttpState::Done {
                    let load_job = Arc::new(CommunityIconLoadJob::new(
                        ctx.client.storage.clone(),
                        &job.community_id,
                        TYPE_SAVE,
                    ));
                    ctx.client.jobs().add(load_job.clone());
                    self.load_jobs.push_back(load_job);
                }
                self.download_jobs.pop_front();
            }
        }

        // Rescan for changed communities only when necessary
        let sb = ctx.client.server_browser.clone();
        let sb = sb.borrow();
        if !sb.ddnet_info_available() || self.info_sha256 == sb.ddnet_info_sha256() {
            return;
        }
        self.info_sha256 = sb.ddnet_info_sha256();

        // Remove icons for removed communities
        {
            self.community_icons.retain_mut(|icon| {
                if sb.community(&icon.community_id).is_none() {
                    gfx.unload_texture(&mut icon.org_texture);
                    gfx.unload_texture(&mut icon.grey_texture);
                    false
                } else {
                    true
                }
            });
        }

        // Find added and updated community icons
        for community in sb.communities() {
            let Some(icon_sha256) = community.icon_sha256 else {
                continue;
            };
            let community_id = &community.id;
            let existing_icon = self.find(community_id);
            let existing_download = self
                .download_jobs
                .iter()
                .any(|j| j.community_id == *community_id);
            if !existing_download && existing_icon.is_none_or(|i| i.sha256 != icon_sha256) {
                let mut req = HttpRequest::new(&community.icon_url);
                let path = format!("communityicons/{community_id}.png");
                req.write_to_file(&ctx.client.storage, &path, TYPE_SAVE);
                req.expect_sha256(icon_sha256);
                req.set_timeout(Timeout::new(0, 0, 0, 0));
                req.set_skip_by_file_time(false); // Always re-download.
                req.set_log_progress(HttpLog::Failure);
                let req = Arc::new(req);
                if let Some(http) = ctx.client.http() {
                    http.run(req.clone());
                }
                self.download_jobs.push_back(CommunityIconDownloadJob {
                    community_id: renet_engine::strutil::copy_trunc_str(
                        community_id,
                        MAX_COMMUNITY_ID_LENGTH,
                    ),
                    http_request: req,
                });
            }
        }
    }
}
