.DEFAULT_GOAL := help
.PHONY: help setup run test dmg release analyze format check clean

APP := apps/rask

help: ## Lista os comandos
	@grep -E '^[a-zA-Z_-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  \033[36m%-18s\033[0m %s\n", $$1, $$2}'

setup: ## Baixa as dependências Rust do app
	cd $(APP) && cargo fetch

run: ## Roda o Rask no macOS
	cd $(APP) && cargo run

test: ## Testes do app (unitários + integração contra um Metro falso em processo)
	cd $(APP) && cargo test

dmg: ## Gera target/dist/Rask-<versão>.dmg (assina se RASK_SIGN_IDENTITY estiver definido)
	$(APP)/packaging/macos/build-dmg.sh

release: ## Builda o .dmg, cria a tag v<versão> e publica a release (gh)
	scripts/release.sh

analyze: ## clippy no app
	cd $(APP) && cargo clippy --all-targets -- -D warnings

format: ## cargo fmt no app
	cd $(APP) && cargo fmt

check: analyze test ## Análise + testes

clean: ## Limpa artefatos de build
	cd $(APP) && cargo clean
