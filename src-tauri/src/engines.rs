use crate::domain::{JobRequest, Operation, Problem};

pub trait Adapter: Sync {
    fn operation(&self) -> Operation;
    fn execute(&self, request: &JobRequest) -> Result<(), Problem>;
}

pub fn adapters() -> &'static [&'static dyn Adapter] {
    #[cfg(debug_assertions)]
    {
        &[&Diagnostic]
    }
    #[cfg(not(debug_assertions))]
    {
        &[]
    }
}

pub fn resolve(id: &str) -> Result<&'static dyn Adapter, Problem> {
    adapters()
        .iter()
        .copied()
        .find(|a| a.operation().id == id)
        .ok_or(Problem {
            code: "unknown_operation",
            message: "Эта операция недоступна в текущей сборке.",
        })
}

#[cfg(debug_assertions)]
struct Diagnostic;

#[cfg(debug_assertions)]
impl Adapter for Diagnostic {
    fn operation(&self) -> Operation {
        Operation {
            id: "dev.check-contract",
            title: "Проверка контракта",
            engine_id: "dev.serde",
        }
    }

    fn execute(&self, request: &JobRequest) -> Result<(), Problem> {
        let round_trip = serde_json::to_vec(request)
            .and_then(|bytes| serde_json::from_slice::<JobRequest>(&bytes));
        match round_trip {
            Ok(decoded) if decoded == *request => Ok(()),
            _ => Err(Problem {
                code: "contract_error",
                message: "Данные задачи изменились при сериализации.",
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_matches_build_profile() {
        assert_eq!(
            resolve("dev.check-contract").is_ok(),
            cfg!(debug_assertions)
        );
        assert!(resolve("unknown").is_err());
    }

    #[test]
    fn wire_request_is_strict() {
        let raw = include_str!("../../tests/fixtures/diagnostic-request.json");
        let request: JobRequest = serde_json::from_str(raw).unwrap();
        assert_eq!(request.operation_id, "dev.check-contract");
        assert_eq!(
            serde_json::to_value(request).unwrap(),
            serde_json::from_str::<serde_json::Value>(raw).unwrap()
        );
        assert!(serde_json::from_str::<JobRequest>(
            r#"{"operationId":"dev.check-contract","options":{"path":"unexpected"}}"#
        )
        .is_err());
    }
}
