# Supernote to Obsidian Workflow

Converts Supernote .note files to clean markdown in Obsidian using AWS Textract + Claude AI for enhanced handwriting recognition.

Built on top of the excellent [supernote_pdf](https://github.com/RohanGautam/supernote_pdf) tool by RohanGautam for .note to PDF conversion.

## Features

- **Smart handwriting cleanup**: Claude AI fixes messy handwriting, spelling errors, and grammar
- **Intelligent topic detection**: Automatically splits notebooks into separate notes based on page headers and content changes
- **Multi-page support**: Handles large notebooks by splitting into individual pages for processing
- **Batch processing**: Handle single files or entire directories
- **Auto-import**: Direct integration with Obsidian via Advanced URI plugin
- **Fast & reliable**: Built in Rust for performance and safety
- **Clean processing**: Uses temporary directories for PDF splitting with automatic cleanup

## Prerequisites

1. **AWS Account** with:
   - Textract access
   - Bedrock access for Claude models
   - AWS credentials configured

2. **Obsidian** with Advanced URI plugin installed

3. **System tools**:
   - Rust toolchain (for building)
   - qpdf (for PDF page splitting): `brew install qpdf`
   - supernote_pdf CLI tool: `cargo install supernote_pdf`

## Setup

```bash
git clone https://github.com/your-username/supernote-workflow.git
cd supernote-workflow
./setup.sh
```

This will:
- Install qpdf for PDF splitting
- Install the supernote_pdf CLI tool from crates.io
- Build and install the binary to ~/bin (or /usr/local/bin)

**Create config file:**
```bash
mkdir -p ~/.config/supernote
cp config.example.json ~/.config/supernote/config.json
# Edit with your settings
```

## Usage

**Single file:**
```bash
supernote-obsidian my_notes.note
```

**Batch process directory:**
```bash
supernote-obsidian /path/to/notes/
```

**Override config settings:**
```bash
supernote-obsidian notes.note --vault "Different Vault" --profile my-aws-profile
```

**Verbose mode for debugging:**
```bash
supernote-obsidian notes.note --verbose
```

**Watch folder for new files (coming soon):**
```bash
supernote-obsidian /path/to/notes/ --watch
```

## How It Works

1. **Convert**: .note files → PDF (using supernote_pdf CLI)
2. **Split**: Large PDFs → individual pages in temporary directory (using qpdf for Textract compatibility)
3. **Extract**: PDF pages → raw text (AWS Textract OCR from all pages)
4. **Detect Topics**: Analyzes page headers and content to identify distinct topics/sections
5. **Enhance**: Raw text → clean text (Claude AI fixes handwriting, converts CAPS to sentence case)
6. **Format**: Clean text → structured markdown with metadata
7. **Import**: Markdown → Obsidian vault (via Advanced URI) - creates separate notes for each topic
8. **Cleanup**: Removes temporary files and directories

## Multi-Page Notes

Multi-page .note files are fully supported:
- Large notebooks are automatically split into individual pages
- Each page is processed separately with Textract (avoids size/complexity limits)
- Text from all pages is extracted and combined
- Claude analyzes page headers and content to detect topic changes
- Creates separate Obsidian notes for each distinct topic/section
- Results in organized notes rather than one massive document

## Output Format

Each note becomes a markdown file with:
- **Smart title extraction**: Uses first line from note content, falls back to filename
- **Source filename** and **daily note link**: `[[2025-08-30]]` format for easy navigation
- **Optional tags**: Configurable tags like `#supernote #handwritten` from config file
- **Claude-enhanced content**: ALL CAPS converted to sentence case, tables formatted as markdown
- **Clean formatting**: No AI attribution footer

## Troubleshooting

**"PDF conversion failed"**
- Ensure Rust toolchain is installed and supernote_pdf CLI is available: `cargo install supernote_pdf`

**"AWS credentials not found"**
- Run `aws configure` or use `--profile` flag for specific AWS profile
- Verify Bedrock access in AWS console

**"Obsidian not opening"**
- Install Advanced URI plugin in Obsidian
- Check vault name matches exactly (case-sensitive)

**Claude errors**
- Ensure Bedrock access for Claude models in your AWS region
- Try different region with `--region` flag

**Title extraction issues**
- Tool uses first non-empty line as title
- Falls back to filename if no suitable title found

**Large file processing**
- Files are automatically split into pages for processing
- Each page must be under 10MB (Textract limit)
- Very large individual pages may still fail

## Cost Considerations

- **Textract**: ~$1.50 per 1000 pages
- **Claude (Haiku)**: ~$0.25 per 1M input tokens
- Typical handwritten note: <$0.01 to process
- Multi-page notes: Cost scales linearly with page count
- Large notebooks (37 pages): ~$0.05-0.10 to process

## License

MIT
