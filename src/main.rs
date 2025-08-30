use anyhow::Result;
use aws_config::BehaviorVersion;
use aws_sdk_bedrockruntime::Client as BedrockClient;
use aws_sdk_textract::Client as TextractClient;
use aws_config::Region;
use chrono::Utc;
use clap::Parser;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

#[derive(Parser)]
struct Args {
    input: String,
    #[arg(short, long)]
    vault: Option<String>,
    #[arg(short, long)]
    region: Option<String>,
    #[arg(short, long)]
    profile: Option<String>,
    #[arg(long)]
    watch: bool,
    #[arg(long)]
    verbose: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct Config {
    vault: Option<String>,
    region: Option<String>,
    profile: Option<String>,
    tags: Option<Vec<String>>,
}

impl Config {
    fn load() -> Self {
        let config_path = dirs::home_dir()
            .map(|home| home.join(".config/supernote/config.json"))
            .unwrap_or_else(|| ".config/supernote/config.json".into());
        
        fs::read_to_string(config_path)
            .ok()
            .and_then(|content| serde_json::from_str(&content).ok())
            .unwrap_or_default()
    }
}

struct Processor {
    textract: TextractClient,
    bedrock: BedrockClient,
}

impl Processor {
    async fn new(region: &str, profile: Option<String>) -> Result<Self> {
        let region = Region::new(region.to_string());
        let mut config_loader = aws_config::defaults(BehaviorVersion::latest())
            .region(region);
        
        if let Some(profile) = profile {
            config_loader = config_loader.profile_name(profile);
        }
        
        let config = config_loader.load().await;
        
        Ok(Self {
            textract: TextractClient::new(&config),
            bedrock: BedrockClient::new(&config),
        })
    }

    fn convert_to_pdf(&self, note_path: &str) -> Result<String> {
        let pdf_path = note_path.replace(".note", ".pdf");
        
        // Remove existing PDF if it exists
        if Path::new(&pdf_path).exists() {
            fs::remove_file(&pdf_path)
                .map_err(|e| anyhow::anyhow!("Failed to remove existing PDF {}: {}", pdf_path, e))?;
        }
        
        let output = Command::new("supernote_pdf")
            .args(["-i", note_path, "-o", &pdf_path])
            .output()
            .map_err(|e| anyhow::anyhow!("Failed to run supernote_pdf: {}. Is it installed?", e))?;
        
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("PDF conversion failed: {}", stderr);
        }
        
        if !Path::new(&pdf_path).exists() {
            anyhow::bail!("PDF file was not created: {}", pdf_path);
        }
        
        Ok(pdf_path)
    }

    fn split_pdf_pages(&self, pdf_path: &str) -> Result<(Vec<String>, String)> {
        let path = Path::new(pdf_path);
        let parent_dir = path.parent().unwrap_or(Path::new("."));
        let stem = path.file_stem().unwrap().to_string_lossy().replace(" ", "_");
        
        // Create temporary directory in same location as the PDF
        let temp_dir = parent_dir.join(format!("supernote_{}_tmp", stem));
        fs::create_dir_all(&temp_dir)?;
        
        // First, get the number of pages
        let page_count_output = Command::new("qpdf")
            .args(["--show-npages", pdf_path])
            .output()?;
            
        if !page_count_output.status.success() {
            return Ok((vec![pdf_path.to_string()], String::new()));
        }
        
        let page_count: usize = String::from_utf8_lossy(&page_count_output.stdout)
            .trim()
            .parse()
            .unwrap_or(1);
            
        if page_count <= 1 {
            return Ok((vec![pdf_path.to_string()], String::new()));
        }
        
        // Split each page individually into temp directory
        let mut page_files = Vec::new();
        for i in 1..=page_count {
            let page_file = temp_dir.join(format!("{}_page_{:02}.pdf", stem, i));
            
            let output = Command::new("qpdf")
                .args([
                    pdf_path,
                    "--pages", ".", &i.to_string(), "--",
                    page_file.to_string_lossy().as_ref()
                ])
                .output();
                
            if let Ok(result) = output {
                if result.status.success() && page_file.exists() {
                    page_files.push(page_file.to_string_lossy().to_string());
                }
            }
        }
        
        if page_files.is_empty() {
            Ok((vec![pdf_path.to_string()], String::new()))
        } else {
            Ok((page_files, temp_dir.to_string_lossy().to_string()))
        }
    }

    async fn extract_text(&self, pdf_path: &str, verbose: bool) -> Result<String> {
        let pdf_bytes = fs::read(pdf_path)?;
        if pdf_bytes.is_empty() {
            anyhow::bail!("PDF file is empty");
        }
        
        let size_mb = pdf_bytes.len() as f64 / 1024.0 / 1024.0;
        if verbose {
            println!("    PDF size: {} bytes ({:.1} MB)", pdf_bytes.len(), size_mb);
            println!("    Calling Textract API...");
        }
        
        if pdf_bytes.len() > 10 * 1024 * 1024 {
            anyhow::bail!("PDF too large ({:.1} MB). Textract limit is 10MB", size_mb);
        }
        
        let textract_future = self.textract
            .detect_document_text()
            .document(
                aws_sdk_textract::types::Document::builder()
                    .bytes(pdf_bytes.into())
                    .build()
            )
            .send();
            
        let response = tokio::time::timeout(Duration::from_secs(60), textract_future)
            .await
            .map_err(|_| anyhow::anyhow!("Textract API timeout after 60 seconds"))?
            .map_err(|e| anyhow::anyhow!("Textract API error: {}", e))?;

        if verbose { println!("    Textract response received"); }

        let text = response.blocks()
            .iter()
            .filter(|block| block.block_type() == Some(&aws_sdk_textract::types::BlockType::Line))
            .filter_map(|block| block.text())
            .collect::<Vec<_>>()
            .join("\n");

        if text.is_empty() {
            anyhow::bail!("No text extracted from PDF");
        }

        Ok(text)
    }

    async fn detect_topics(&self, pages_text: &[String]) -> Result<Vec<(String, String)>> {
        if pages_text.len() <= 1 {
            return Ok(vec![("Single Note".to_string(), pages_text.join("\n\n"))]);
        }
        
        // First, normalize and extract headers from each page
        let mut page_info = Vec::new();
        for (i, page) in pages_text.iter().enumerate() {
            let lines: Vec<&str> = page.lines().take(3).collect();
            let header = lines.join(" ").trim().to_string();
            let content_preview = page.lines().take(10).collect::<Vec<_>>().join(" ");
            
            page_info.push(format!(
                "PAGE {}: HEADER=\"{}\" CONTENT_PREVIEW=\"{}\"", 
                i + 1, 
                if header.is_empty() { "[blank]" } else { &header },
                content_preview.chars().take(200).collect::<String>()
            ));
        }
        
        let analysis_text = page_info.join("\n");
        
        let prompt = format!(
            "Analyze these page headers and content previews from a handwritten notebook. Compare each page to the previous one.

RULES:
1. Start a NEW topic when BOTH conditions are met:
   - Header is clearly different from previous page
   - Content appears to be about a different subject
2. Keep pages together if header is similar OR content continues the same topic
3. Normalize messy handwriting when comparing (ignore case, spacing, minor spelling)
4. Be conservative - only split when there's a clear topic change

Pages to analyze:
{}

Return ONLY a JSON array showing where to split:
[
  {{\"title\": \"Normalized Header Title\", \"start_page\": 1, \"end_page\": 5}},
  {{\"title\": \"Different Topic Title\", \"start_page\": 6, \"end_page\": 12}}
]

If no clear splits are found, return one group with all pages.",
            analysis_text
        );

        let request = json!({
            "anthropic_version": "bedrock-2023-05-31",
            "max_tokens": 2000,
            "messages": [{"role": "user", "content": prompt}]
        });

        let response = self.bedrock
            .invoke_model()
            .model_id("anthropic.claude-3-haiku-20240307-v1:0")
            .content_type("application/json")
            .body(request.to_string().as_bytes().to_vec().into())
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("Claude topic detection error: {}", e))?;

        let response_body: serde_json::Value = serde_json::from_slice(response.body.as_ref())
            .map_err(|e| anyhow::anyhow!("Failed to parse Claude response: {}", e))?;
            
        let content = response_body["content"][0]["text"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("Claude response missing text content"))?;
        
        // Extract JSON from Claude's response
        if let Some(start) = content.find('[') {
            if let Some(end) = content.rfind(']') {
                let json_str = &content[start..=end];
                if let Ok(groups) = serde_json::from_str::<Vec<serde_json::Value>>(json_str) {
                    let mut result = Vec::new();
                    for group in groups {
                        if let (Some(title), Some(start_page), Some(end_page)) = (
                            group["title"].as_str(),
                            group["start_page"].as_u64(),
                            group["end_page"].as_u64()
                        ) {
                            let mut topic_content = Vec::new();
                            for page_num in start_page..=end_page {
                                let idx = (page_num as usize).saturating_sub(1);
                                if idx < pages_text.len() {
                                    topic_content.push(format!("=== PAGE {} ===\n{}", page_num, pages_text[idx]));
                                }
                            }
                            if !topic_content.is_empty() {
                                result.push((title.to_string(), topic_content.join("\n\n")));
                            }
                        }
                    }
                    if result.len() > 1 {
                        return Ok(result);
                    }
                }
            }
        }
        
        // Fallback: treat as single topic
        let combined_text = pages_text.iter().enumerate()
            .map(|(i, page)| format!("=== PAGE {} ===\n{}", i + 1, page))
            .collect::<Vec<_>>()
            .join("\n\n");
        Ok(vec![("Multi-page Note".to_string(), combined_text)])
    }

    async fn enhance_with_claude(&self, raw_text: &str, _filename: &str) -> Result<String> {
        if raw_text.trim().is_empty() {
            anyhow::bail!("No text to enhance - Textract returned empty result");
        }
        
        let prompt = format!(
            "Convert this handwritten text to proper markdown format. Apply these rules:
- Convert ALL CAPS to sentence case
- Format tables as markdown tables with | separators
- Use **bold** for emphasis, *italic* for secondary emphasis
- Create proper headings with # ## ### as appropriate
- Format lists with - or 1. 2. 3.
- Use > for blockquotes if applicable
- Format code with `backticks` or ```code blocks```
- Create links as [text](url) if URLs are present
Output ONLY the formatted markdown:

{}",
            raw_text
        );

        let request = json!({
            "anthropic_version": "bedrock-2023-05-31",
            "max_tokens": 4000,
            "messages": [{"role": "user", "content": prompt}]
        });

        let response = self.bedrock
            .invoke_model()
            .model_id("anthropic.claude-3-haiku-20240307-v1:0")
            .content_type("application/json")
            .body(request.to_string().as_bytes().to_vec().into())
            .send()
            .await
            .map_err(|e| {
                println!("    Full Claude error: {:?}", e);
                anyhow::anyhow!("Claude API error: {}. Check Bedrock permissions and region.", e)
            })?;

        let response_body: serde_json::Value = serde_json::from_slice(response.body.as_ref())
            .map_err(|e| anyhow::anyhow!("Failed to parse Claude response: {}", e))?;
            
        let mut content = response_body["content"][0]["text"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("Claude response missing text content"))?
            .to_string();
        
        // Strip common preambles if Claude adds them anyway
        let preambles = [
            "Here is the cleaned text in Markdown format:",
            "Here's the cleaned text:",
            "Here is the processed text:",
            "Here's the processed text:",
        ];
        
        for preamble in &preambles {
            if content.starts_with(preamble) {
                content = content.strip_prefix(preamble).unwrap().trim().to_string();
                break;
            }
        }
        
        if content.trim().is_empty() {
            anyhow::bail!("Claude returned empty content");
        }
        
        Ok(content)
    }

    fn extract_title(&self, content: &str, filename: &str) -> String {
        // Look for first non-empty line as title
        let first_line = content
            .lines()
            .map(|line| line.trim())
            .find(|line| !line.is_empty());
        
        match first_line {
            Some(title) => {
                // Remove markdown heading markers if present
                let clean_title = title.trim_start_matches('#').trim();
                if clean_title.is_empty() {
                    Path::new(filename).file_stem().unwrap().to_string_lossy().to_string()
                } else {
                    clean_title.to_string()
                }
            },
            None => Path::new(filename).file_stem().unwrap().to_string_lossy().to_string()
        }
    }

    fn create_markdown(&self, content: &str, filename: &str, tags: &Option<Vec<String>>) -> String {
        let title = self.extract_title(content, filename);
        let date_link = Utc::now().format("[[%Y-%m-%d]]");
        let source_name = Path::new(filename).file_name().unwrap().to_string_lossy();
        
        let tag_line = match tags {
            Some(tags) if !tags.is_empty() => {
                let formatted_tags = tags.iter()
                    .map(|tag| if tag.starts_with('#') { tag.clone() } else { format!("#{}", tag) })
                    .collect::<Vec<_>>()
                    .join(" ");
                format!("\n\n{}", formatted_tags)
            },
            _ => String::new()
        };
        
        format!("# {}\n\n**Source:** {}\n**Imported:** {}{}\n\n---\n\n{}", 
                title, source_name, date_link, tag_line, content)
    }

    fn add_to_obsidian(&self, markdown: &str, content: &str, title_or_filename: &str, vault: &str) -> Result<()> {
        let title = if title_or_filename.contains('/') || title_or_filename.ends_with(".note") {
            self.extract_title(content, title_or_filename)
        } else {
            title_or_filename.to_string()
        };
        
        let encoded_vault = urlencoding::encode(vault);
        let encoded_title = urlencoding::encode(&title);
        let encoded_content = urlencoding::encode(markdown);
        let uri = format!("obsidian://new?vault={}&name={}&content={}", encoded_vault, encoded_title, encoded_content);
        
        let output = Command::new("open")
            .arg(&uri)
            .output()
            .map_err(|e| anyhow::anyhow!("Failed to open Obsidian URI: {}. Is macOS 'open' command available?", e))?;
            
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("Failed to open Obsidian: {}. Check if Advanced URI plugin is installed.", stderr);
        }
        
        println!("Added '{}' to vault '{}'", title, vault);
        Ok(())
    }

    async fn process_file(&self, note_path: &str, vault: &str, tags: &Option<Vec<String>>, verbose: bool) -> Result<()> {
        println!("Processing: {}", note_path);
        
        if !Path::new(note_path).exists() {
            anyhow::bail!("Note file not found: {}", note_path);
        }
        
        if verbose { println!("  Converting to PDF..."); }
        let pdf_path = self.convert_to_pdf(note_path)
            .map_err(|e| anyhow::anyhow!("PDF conversion failed: {}", e))?;
        if verbose { println!("  PDF created: {}", pdf_path); }
        
        if verbose { println!("  Splitting PDF into pages..."); }
        let (page_files, temp_dir) = self.split_pdf_pages(&pdf_path)?;
        if verbose { println!("  Split into {} pages", page_files.len()); }
        
        let mut all_text = Vec::new();
        
        for (i, page_file) in page_files.iter().enumerate() {
            println!("  Processing page {} of {}...", i + 1, page_files.len());
            
            if verbose {
                let pdf_bytes = fs::read(page_file).unwrap_or_default();
                let size_mb = pdf_bytes.len() as f64 / 1024.0 / 1024.0;
                println!("    PDF size: {} bytes ({:.1} MB)", pdf_bytes.len(), size_mb);
                println!("    Calling Textract API...");
            }
            
            match self.extract_text(page_file, verbose).await {
                Ok(text) => {
                    if verbose { println!("    Textract response received"); }
                    if !text.trim().is_empty() {
                        all_text.push(text);
                    }
                },
                Err(e) => {
                    println!("    Warning: Failed to extract text from page {}: {}", i + 1, e);
                }
            }
        }
        
        if all_text.is_empty() {
            anyhow::bail!("No text extracted from any pages");
        }
        
        let raw_text = all_text.join("\n\n");
        if verbose { 
            println!("  Combined text extracted ({} chars):", raw_text.len());
            println!("  First 200 chars: {}", raw_text.chars().take(200).collect::<String>());
        }
        
        if verbose { println!("  Detecting topics..."); }
        let topics = self.detect_topics(&all_text).await
            .map_err(|e| anyhow::anyhow!("Topic detection failed: {}", e))?;
        if verbose { println!("  Found {} topics", topics.len()); }
        
        for (i, (title, content)) in topics.iter().enumerate() {
            if verbose { println!("  Processing topic {} of {}: '{}'", i + 1, topics.len(), title); }
            
            let enhanced_text = self.enhance_with_claude(content, note_path).await
                .map_err(|e| anyhow::anyhow!("Claude enhancement failed for '{}': {}", title, e))?;
            
            let markdown = self.create_markdown(&enhanced_text, note_path, tags);
            
            self.add_to_obsidian(&markdown, &enhanced_text, &title, vault)
                .map_err(|e| anyhow::anyhow!("Obsidian import failed for '{}': {}", title, e))?;
        }
        
        // Cleanup all PDF files and temp directory
        let _ = fs::remove_file(&pdf_path);
        if !temp_dir.is_empty() {
            let _ = fs::remove_dir_all(&temp_dir);
        }
        if verbose { println!("  Cleanup complete"); }
        
        Ok(())
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let config = Config::load();
    
    let vault = args.vault.or(config.vault).expect("Vault required (use --vault or config file)");
    let region = args.region.or(config.region).unwrap_or_else(|| "us-east-1".to_string());
    let profile = args.profile.or(config.profile);
    
    let processor = Processor::new(&region, profile).await?;
    let path = Path::new(&args.input);
    
    if args.watch && path.is_dir() {
        println!("Watching {} for new .note files...", args.input);
        // TODO: Add file watching logic here
        return Ok(());
    }
    
    if path.is_file() && args.input.ends_with(".note") {
        processor.process_file(&args.input, &vault, &config.tags, args.verbose).await?;
    } else if path.is_dir() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            if entry.path().extension().map_or(false, |ext| ext == "note") {
                let _ = processor.process_file(&entry.path().to_string_lossy(), &vault, &config.tags, args.verbose).await;
            }
        }
    }
    
    Ok(())
}
