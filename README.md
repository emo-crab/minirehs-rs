<!-- Improved compatibility of back to top link: See: https://github.com/emo-rust/minirehs-rs/pull/73 -->
<a name="readme-top"></a>
<!--
*** Thanks for checking out the minirehs-rs. If you have a suggestion
*** that would make this better, please fork the repo and create a pull request
*** or simply open an issue with the tag "enhancement".
*** Don't forget to give the project a star!
*** Thanks again! Now go create something AMAZING! :D
-->



<!-- PROJECT SHIELDS -->
<!--
*** I'm using markdown "reference style" links for readability.
*** Reference links are enclosed in brackets [ ] instead of parentheses ( ).
*** See the bottom of this document for the declaration of the reference variables
*** for contributors-url, forks-url, etc. This is an optional, concise syntax you may use.
*** https://www.markdownguide.org/basic-syntax/#reference-style-links
-->
[![Contributors][contributors-shield]][contributors-url]
[![Forks][forks-shield]][forks-url]
[![Stargazers][stars-shield]][stars-url]
[![Issues][issues-shield]][issues-url]
[![MIT License][license-shield]][license-url]
[![LinkedIn][linkedin-shield]][linkedin-url]



<!-- PROJECT LOGO -->
<br />
<div align="center">
  <a href="https://github.com/emo-rust/minirehs-rs">
    <img src="images/logo.png" alt="Logo" width="80" height="80">
  </a>

  <h3 align="center">minirehs-rs</h3>

  <p align="center">
    A Rust rewrite of minirehs (mini Regex Hyperscan) — a multi-regex batch matching engine with a compile-then-scan model, rewritten in pure Rust.
    <br />
    <a href="https://github.com/emo-rust/minirehs-rs"><strong>Explore the docs »</strong></a>
    <br />
    <br />
    <a href="https://github.com/emo-rust/minirehs-rs">View Demo</a>
    ·
    <a href="https://github.com/emo-rust/minirehs-rs/issues">Report Bug</a>
    ·
    <a href="https://github.com/emo-rust/minirehs-rs/issues">Request Feature</a>
  </p>
</div>



<!-- TABLE OF CONTENTS -->
<details>
  <summary>Table of Contents</summary>
  <ol>
    <li>
      <a href="#about-the-project">About The Project</a>
      <ul>
        <li><a href="#built-with">Built With</a></li>
      </ul>
    </li>
    <li>
      <a href="#getting-started">Getting Started</a>
      <ul>
        <li><a href="#prerequisites">Prerequisites</a></li>
        <li><a href="#installation">Installation</a></li>
      </ul>
    </li>
    <li><a href="#usage">Usage</a></li>
    <li><a href="#roadmap">Roadmap</a></li>
    <li><a href="#contributing">Contributing</a></li>
    <li><a href="#license">License</a></li>
    <li><a href="#contact">Contact</a></li>
    <li><a href="#acknowledgments">Acknowledgments</a></li>
  </ol>
</details>



<!-- ABOUT THE PROJECT -->
## About The Project

minirehs-rs is a Rust rewrite of [minirehs](https://github.com/yaklang/minirehs) (mini Regex Hyperscan), a multi-regex batch matching engine. It follows the Hyperscan "compile then scan" model: hundreds of regular expressions are compiled once into an immutable database, then input is scanned in a single pass with a literal prefilter that locates candidates before per-pattern verification — avoiding the O(patterns x bytes) cost of matching each regex over the full input.

Key features (target):
* Unified compilation of a pattern set into an immutable `Database`
* Literal prefilter (Aho-Corasick / Glushkov bit-parallel NFA) to cut verification work
* Existence and exact-offset match semantics, backend tiers with differential testing
* Compile-image marshal/load with a disk cache
* Pure Rust implementation (the original's C99 SIMD kernels and cgo PCRE2 are re-implemented, not linked)

This repository is scaffolded from the `emo-crab/rust-template` and will be built out milestone by milestone; see the workspace issue KALI for scope and acceptance.

<p align="right">(<a href="#readme-top">back to top</a>)</p>



### Built With

This template is configured for Rust projects and includes:

* [![Rust][Rust-badge]][Rust-url]
* [cargo-generate](https://github.com/cargo-generate/cargo-generate) - Template generation tool
* [thiserror](https://github.com/dtolnay/thiserror) - Error handling
* Rust 2024 edition

<p align="right">(<a href="#readme-top">back to top</a>)</p>



<!-- GETTING STARTED -->
## Getting Started

This template is designed to work with [cargo-generate](https://github.com/cargo-generate/cargo-generate), which allows you to quickly create a new Rust project from this template.

### Prerequisites

First, you need to install cargo-generate:

```sh
cargo install cargo-generate
```

### Installation

To create a new project from this template, use the following command:

```sh
cargo generate --git https://github.com/emo-rust/minirehs-rs
```

You'll be prompted to provide:
- **Project name**: The name of your new project
- **GitHub username**: Your GitHub username or organization name
- **Project description**: A brief description of your project

Alternatively, you can clone this repository and use it as a starting point:

```sh
git clone https://github.com/emo-rust/minirehs-rs.git
cd minirehs-rs
# Make your changes
```

<p align="right">(<a href="#readme-top">back to top</a>)</p>



<!-- USAGE EXAMPLES -->
## Usage

After generating your project from this template, you can:

1. Build your project:
   ```sh
   cargo build
   ```

2. Run tests:
   ```sh
   cargo test
   ```

3. Run your project (if you add a binary):
   ```sh
   cargo run
   ```

4. Format your code:
   ```sh
   cargo fmt
   ```

5. Run linting:
   ```sh
   cargo clippy
   ```

This template includes optimized release profiles for smaller binary sizes and better performance. Check the `Cargo.toml` file for details.

<p align="right">(<a href="#readme-top">back to top</a>)</p>



<!-- ROADMAP -->
## Roadmap

- [x] Add Changelog
- [x] Add back to top links
- [ ] Add Additional Templates w/ Examples
- [ ] Add "components" document to easily copy & paste sections of the readme
- [ ] Multi-language Support
    - [ ] Chinese
    - [ ] Spanish

See the [open issues](https://github.com/emo-rust/minirehs-rs/issues) for a full list of proposed features (and known issues).

<p align="right">(<a href="#readme-top">back to top</a>)</p>



<!-- CONTRIBUTING -->
## Contributing

Contributions are what make the open source community such an amazing place to learn, inspire, and create. Any contributions you make are **greatly appreciated**.

If you have a suggestion that would make this better, please fork the repo and create a pull request. You can also simply open an issue with the tag "enhancement".
Don't forget to give the project a star! Thanks again!

1. Fork the Project
2. Create your Feature Branch (`git checkout -b feature/AmazingFeature`)
3. Commit your Changes (`git commit -m 'Add some AmazingFeature'`)
4. Push to the Branch (`git push origin feature/AmazingFeature`)
5. Open a Pull Request

<p align="right">(<a href="#readme-top">back to top</a>)</p>



<!-- LICENSE -->
## License

Distributed under the MIT License. See `LICENSE` for more information.

<p align="right">(<a href="#readme-top">back to top</a>)</p>



<!-- CONTACT -->
## Contact

Your Name - [@your_twitter](https://twitter.com/Kali_Team) - email@example.com

Project Link: [https://github.com/emo-rust/minirehs-rs](https://github.com/emo-rust/minirehs-rs)

<p align="right">(<a href="#readme-top">back to top</a>)</p>



<!-- ACKNOWLEDGMENTS -->
## Acknowledgments

Use this space to list resources you find helpful and would like to give credit to. I've included a few of my favorites to kick things off!

* [Choose an Open Source License](https://choosealicense.com)
* [GitHub Emoji Cheat Sheet](https://www.webpagefx.com/tools/emoji-cheat-sheet)
* [Malven's Flexbox Cheatsheet](https://flexbox.malven.co/)
* [Malven's Grid Cheatsheet](https://grid.malven.co/)
* [Img Shields](https://shields.io)
* [GitHub Pages](https://pages.github.com)
* [Font Awesome](https://fontawesome.com)
* [React Icons](https://react-icons.github.io/react-icons/search)

<p align="right">(<a href="#readme-top">back to top</a>)</p>



<!-- MARKDOWN LINKS & IMAGES -->
<!-- https://www.markdownguide.org/basic-syntax/#reference-style-links -->
[contributors-shield]: https://img.shields.io/github/contributors/minirehs/minirehs-rs.svg?style=for-the-badge
[contributors-url]: https://github.com/emo-rust/minirehs-rs/graphs/contributors
[forks-shield]: https://img.shields.io/github/forks/minirehs/minirehs-rs.svg?style=for-the-badge
[forks-url]: https://github.com/emo-rust/minirehs-rs/network/members
[stars-shield]: https://img.shields.io/github/stars/minirehs/minirehs-rs.svg?style=for-the-badge
[stars-url]: https://github.com/emo-rust/minirehs-rs/stargazers
[issues-shield]: https://img.shields.io/github/issues/minirehs/minirehs-rs.svg?style=for-the-badge
[issues-url]: https://github.com/emo-rust/minirehs-rs/issues
[license-shield]: https://img.shields.io/github/license/minirehs/minirehs-rs.svg?style=for-the-badge
[license-url]: https://github.com/emo-rust/minirehs-rs/blob/master/LICENSE.txt
[linkedin-shield]: https://img.shields.io/badge/-LinkedIn-black.svg?style=for-the-badge&logo=linkedin&colorB=555
[linkedin-url]: https://linkedin.com/in/minirehs
[product-screenshot]: images/screenshot.png
[Rust-badge]: https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white
[Rust-url]: https://www.rust-lang.org/
[Next.js]: https://img.shields.io/badge/next.js-000000?style=for-the-badge&logo=nextdotjs&logoColor=white
[Next-url]: https://nextjs.org/
[React.js]: https://img.shields.io/badge/React-20232A?style=for-the-badge&logo=react&logoColor=61DAFB
[React-url]: https://reactjs.org/
[Vue.js]: https://img.shields.io/badge/Vue.js-35495E?style=for-the-badge&logo=vuedotjs&logoColor=4FC08D
[Vue-url]: https://vuejs.org/
[Angular.io]: https://img.shields.io/badge/Angular-DD0031?style=for-the-badge&logo=angular&logoColor=white
[Angular-url]: https://angular.io/
[Svelte.dev]: https://img.shields.io/badge/Svelte-4A4A55?style=for-the-badge&logo=svelte&logoColor=FF3E00
[Svelte-url]: https://svelte.dev/
[Laravel.com]: https://img.shields.io/badge/Laravel-FF2D20?style=for-the-badge&logo=laravel&logoColor=white
[Laravel-url]: https://laravel.com
[Bootstrap.com]: https://img.shields.io/badge/Bootstrap-563D7C?style=for-the-badge&logo=bootstrap&logoColor=white
[Bootstrap-url]: https://getbootstrap.com
[JQuery.com]: https://img.shields.io/badge/jQuery-0769AD?style=for-the-badge&logo=jquery&logoColor=white
[JQuery-url]: https://jquery.com
