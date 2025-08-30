# Contributing

Thanks for your interest in contributing to the Supernote to Obsidian workflow!

## Development Setup

1. **Prerequisites:**
   - Rust toolchain
   - AWS account with Textract and Bedrock access
   - qpdf: `brew install qpdf`
   - supernote_pdf: `cargo install supernote_pdf`

2. **Clone and build:**
   ```bash
   git clone <repo-url>
   cd supernote-workflow
   cargo build
   ```

3. **Configuration:**
   - Copy `config.example.json` to `~/.config/supernote/config.json`
   - Update with your AWS profile and Obsidian vault name

## Testing

Test with various .note files:
- Small single-page notes
- Large multi-page notebooks
- Different handwriting styles

## Pull Requests

1. Fork the repository
2. Create a feature branch
3. Make your changes
4. Test thoroughly
5. Submit a pull request

## Issues

Please include:
- Operating system
- Rust version
- Error messages (use `--verbose` flag)
- Sample .note file if possible (without sensitive content)

## Code Style

- Follow standard Rust formatting (`cargo fmt`)
- Add error handling for new features
- Include verbose logging for debugging
