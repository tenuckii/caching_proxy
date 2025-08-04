use std::{
    collections::HashMap,
    env,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{OnceLock, RwLock},
};

static CACHE: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();

fn cache() -> &'static RwLock<HashMap<String, String>> {
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn main() -> std::io::Result<()> {
    let (port, origin) = parse_args();

    let bind_addr = format!("127.0.0.1:{}", port);
    let listener = TcpListener::bind(&bind_addr)?;

    for stream in listener.incoming() {
        let stream = stream.unwrap();
        handle_connection(stream, origin.clone());
    }

    Ok(())
}

fn handle_connection(mut stream: TcpStream, origin: String) {
    let buf_reader = BufReader::new(&stream);
    let http_request: Vec<String> = buf_reader
        .lines()
        .map(|result| result.unwrap())
        .take_while(|line| !line.is_empty())
        .collect();

    if let Some(mut response) = in_cache(http_request.get(0).unwrap().clone()) {
        response = add_cached_header(&response, true);
        if let Err(err) = stream.write_all(response.as_bytes()) {
            eprintln!("Failed to write response: {}", err);
        }
    } else {
        match handle_request(http_request.clone(), origin) {
            Ok(mut response) => {
                response = add_cached_header(&response, false);
                add_to_cache(http_request.get(0).unwrap().clone(), response.clone());
                if let Err(err) = stream.write_all(response.as_bytes()) {
                    eprintln!("Failed to write response: {}", err);
                }
            }
            Err(err) => {
                eprintln!("Error handling request: {}", err);
                let error_proxy = "HTTP/1.1 500 Internal server\r\n\r\nProxy Error";
                if let Err(err) = stream.write_all(error_proxy.as_bytes()) {
                    eprintln!("Failed to write response: {}", err);
                }
            }
        }
    }
}

fn handle_request(
    mut request: Vec<String>,
    origin: String,
) -> Result<String, Box<dyn std::error::Error>> {
    let is_https = origin.starts_with("https://");
    let host = origin
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_string();

    let port = if is_https { 443 } else { 80 };

    if let Some(host_line) = request
        .iter_mut()
        .find(|line| line.to_lowercase().starts_with("host:"))
    {
        *host_line = format!("Host: {}", host);
    } else {
        request.insert(1, format!("Host: {}", host));
    }

    request.push("Connection: close".to_string());

    let raw = format!("{}\r\n\r\n", request.join("\r\n"));

    let response = if is_https {
        http_request(&host, port, &raw)?
    } else {
        http_request(&host, port, &raw)?
    };

    Ok(response)
}

fn http_request(
    host: &str,
    port: u16,
    resquest: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let mut stream = TcpStream::connect((host, port))?;
    stream.write_all(resquest.as_bytes())?;

    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    Ok(response)
}

fn parse_args() -> (u16, String) {
    let mut port: Option<u16> = None;
    let mut origin: Option<String> = None;
    let mut args = env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => {
                let value = args.next().unwrap_or_else(|| {
                    eprintln!("--port require a value");
                    std::process::exit(1);
                });
                port = match value.parse::<u16>() {
                    Ok(p) => Some(p),
                    Err(_) => {
                        eprintln!("Error: `{}` is not a valid port", value);
                        std::process::exit(1);
                    }
                }
            }
            "--origin" => {
                origin = Some(args.next().unwrap_or_else(|| {
                    eprintln!("--origin require a value");
                    std::process::exit(1);
                }));
            }
            other => {
                eprintln!("error: unknown argument: `{}`", other);
                std::process::exit(1);
            }
        }
    }
    (
        port.unwrap_or_else(|| {
            eprintln!("--port is require");
            std::process::exit(1)
        }),
        origin.unwrap_or_else(|| {
            eprintln!("--origin is require");
            std::process::exit(1)
        }),
    )
}

fn add_cached_header(response: &String, is_cached: bool) -> String{
    let mut response: Vec<String> = response.split("\r\n").map(|s| s.to_string()).collect();

    let cached = if is_cached {"HIT"} else {"MISS"};
    if let Some(x_cache) = response.iter_mut()
        .find(|line| line.to_lowercase().starts_with("x-cache:")){
            *x_cache = format!("X-Cache: {}",cached);
    }
    else{
        let x_cache = format!("X-Cache: {}", cached);
        response.insert(1,x_cache);
        response.insert(2,"X-Proxy-Server: Caching-Proxy/0.0.0".to_string());
    }


    format!("{}\r\n\r\n", response.join("\r\n"))
}

fn add_to_cache(key: String, response: String) {
    let mut writer = cache().write().unwrap();
    writer.insert(key, response);
}

fn in_cache(key: String) -> Option<String> {
    let reader = cache().read().unwrap();
    match reader.get(&key) {
        Some(response) => Some(response.clone()),
        None => None,
    }
}

