mod config;
mod db;
mod handlers;
mod middleware;
mod models;

use actix_web::{App, HttpServer, web};
use actix_web::middleware::Logger;

#[tokio::main]
async fn main() -> std::io::Result<()> {
    dotenvy::dotenv().ok();
    env_logger::init();

    let config = config::Config::from_env();
    let pool = db::init_pool(&config.database_url).await;

    // Ensure upload directories exist
    std::fs::create_dir_all(format!("{}/wallpapers", config.upload_dir)).ok();
    std::fs::create_dir_all(format!("{}/avatars", config.upload_dir)).ok();

    let bind_addr = format!("{}:{}", config.host, config.port);
    log::info!("Starting Prism server on {}", bind_addr);

    let cfg = config.clone();
    HttpServer::new(move || {
        App::new()
            .wrap(Logger::default())
            .app_data(web::Data::new(pool.clone()))
            .app_data(web::Data::new(cfg.clone()))
            // Public auth
            .service(handlers::auth::register)
            .service(handlers::auth::login)
            // Public wallpaper listing
            .service(handlers::wallpapers::list_wallpapers)
            // Private: own wallpapers (must be registered before the {id} routes)
            .service(handlers::wallpapers::my_wallpapers)
            // Private: wallpaper actions
            .service(handlers::wallpapers::submit_wallpaper)
            .service(handlers::wallpapers::toggle_like)
            .service(handlers::wallpapers::delete_wallpaper)
            // Private: profile
            .service(handlers::profile::get_profile)
            .service(handlers::profile::update_profile)
            .service(handlers::profile::upload_avatar)
            // Moderator
            .service(handlers::moderator::list_pending)
            .service(handlers::moderator::review_wallpaper)
            .service(handlers::moderator::review_history)
            // Admin
            .service(handlers::admin::list_users)
            .service(handlers::admin::set_user_role)
            .service(handlers::admin::delete_user)
            .service(handlers::admin::system_stats)
            // Serve uploaded files statically
            .service(
                actix_web::web::resource("/uploads/{filename:.*}")
                    .route(web::get().to(serve_upload))
            )
    })
    .bind(&bind_addr)?
    .run()
    .await
}

async fn serve_upload(
    config: web::Data<config::Config>,
    path: web::Path<String>,
) -> actix_web::Result<actix_web::HttpResponse> {
    let filename = path.into_inner();
    // Prevent directory traversal
    if filename.contains("..") {
        return Ok(actix_web::HttpResponse::BadRequest().finish());
    }
    let file_path = format!("{}/{}", config.upload_dir, filename);
    match std::fs::read(&file_path) {
        Ok(bytes) => {
            let content_type = if file_path.ends_with(".png") {
                "image/png"
            } else if file_path.ends_with(".jpg") || file_path.ends_with(".jpeg") {
                "image/jpeg"
            } else if file_path.ends_with(".webp") {
                "image/webp"
            } else {
                "application/octet-stream"
            };
            Ok(actix_web::HttpResponse::Ok()
                .content_type(content_type)
                .body(bytes))
        }
        Err(_) => Ok(actix_web::HttpResponse::NotFound().finish()),
    }
}
