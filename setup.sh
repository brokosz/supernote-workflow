#!/bin/bash
set -e

echo "Setting up Supernote to Obsidian workflow..."

# Check if Rust is installed
if ! command -v cargo &> /dev/null; then
    echo "❌ Rust not found. Please install Rust first:"
    echo "   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
    exit 1
fi

# Install qpdf for PDF splitting
echo "📄 Installing qpdf for PDF page splitting..."
if command -v brew &> /dev/null; then
    brew install qpdf
else
    echo "❌ Homebrew not found. Please install qpdf manually:"
    echo "   https://qpdf.sourceforge.io/"
    exit 1
fi

# Install supernote_pdf CLI tool
echo "📝 Installing supernote_pdf CLI tool..."
cargo install supernote_pdf

# Build the Rust binary
echo "🔨 Building supernote-obsidian binary..."
cargo build --release

# Install binary to PATH
echo "📦 Installing binary to PATH..."
if [ -d "$HOME/bin" ]; then
    cp ./target/release/supernote-obsidian "$HOME/bin/"
    INSTALL_PATH="$HOME/bin"
elif [ -d "/usr/local/bin" ] && [ -w "/usr/local/bin" ]; then
    cp ./target/release/supernote-obsidian "/usr/local/bin/"
    INSTALL_PATH="/usr/local/bin"
else
    echo "⚠️  Could not find writable bin directory. Creating ~/bin..."
    mkdir -p "$HOME/bin"
    cp ./target/release/supernote-obsidian "$HOME/bin/"
    INSTALL_PATH="$HOME/bin"
    echo "⚠️  Add $HOME/bin to your PATH in ~/.zshrc or ~/.bashrc:"
    echo "   export PATH=\"\$HOME/bin:\$PATH\""
fi

# Check if build was successful
if [ -f "$INSTALL_PATH/supernote-obsidian" ]; then
    echo "✅ Setup complete! Binary installed to $INSTALL_PATH"
    echo ""
    echo "Next steps:"
    echo "1. Configure AWS credentials: aws configure"
    echo "2. Install Obsidian Advanced URI plugin"
    echo "3. Create config file: ~/.config/supernote/config.json"
    echo "4. Run: supernote-obsidian your-note.note"
else
    echo "❌ Installation failed. Check the error messages above."
    exit 1
fi
