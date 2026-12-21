use crate::{
    config::{self},
    core::{
        gateway::{
            circuit_breaker::{CircuitBreaker, CircuitBreakerError},
            stripe_models::{
                CustomerInput, CustomerOutput, IntentOutput, PaymentMethodOutput, StripePaymentMethod,
            },
        },
        usecase::driven::gateway::{
            GatewayAPI, GatewayAPIError, GatewayCharge, GatewayPaymentMethod, GatewayUser,
        },
    },
};
use log::error;
use rust_decimal::{Decimal, prelude::ToPrimitive};
use serde::{Deserialize, Serialize};
use std::{str::FromStr, time::Duration};
use uuid::Uuid;

#[derive(Clone)]
pub struct StripeGateway {
    api_key: String,
    url: String,
    id: Option<Uuid>,
    circuit_breaker: CircuitBreaker,
}

#[derive(Serialize, Deserialize)]
struct Intent {
    amount: String,
    currency: String,
    description: String,
}

async fn charge(
    host: &String,
    api_key: &String,
    amount: Decimal,
    description: &str,
    circuit_breaker: &CircuitBreaker,
) -> Result<GatewayCharge, GatewayAPIError> {
    let host = host.clone();
    let api_key = api_key.clone();
    let description = description.to_string();

    circuit_breaker
        .call(|| async move {
            let client = reqwest::Client::new();
            let amount_cents = (amount * Decimal::from(100))
                .to_i64()
                .ok_or_else(|| "Failed to convert amount to cents".to_string())?;
            let payload = Intent {
                amount: amount_cents.to_string(),
                currency: "BRL".into(),
                description: description.clone(),
            };
            let url: String = format!("{host}/v1/payment_intents");
            let resp: Result<reqwest::Response, reqwest::Error> = client
                .post(url)
                .basic_auth(&api_key, None::<&str>)
                .json(&payload)
                .timeout(Duration::from_secs(30))
                .send()
                .await;

            let body = match resp {
                Ok(resp) => {
                    if resp.status().is_success() {
                        resp.json::<IntentOutput>()
                            .await
                            .map_err(|err| format!("GatewayIntegration.charge deserialization: {:?}", err))?
                    } else {
                        error!("GatewayIntegration.charge: Stripe return not 2XX");
                        return Err("Stripe return not 2XX".to_string());
                    }
                }
                Err(err) => {
                    error!("GatewayIntegration.charge :{:?}", err);
                    return Err(format!("HTTP request failed: {:?}", err));
                }
            };

            let gateway_charge: GatewayCharge = GatewayCharge {
                id: body.id,
                amount: amount.to_f32().expect("Amount to able to convert to f32"),
                currency: body.currency,
            };
            Ok(gateway_charge)
        })
        .await
        .map_err(|e| match e {
            CircuitBreakerError::Open => {
                error!("Circuit breaker OPEN: Stripe is unavailable");
                GatewayAPIError::ChargeError
            }
            CircuitBreakerError::CallFailed(msg) => {
                error!("Stripe charge failed: {}", msg);
                GatewayAPIError::ChargeError
            }
        })
}

async fn create_customer(
    host: &String,
    api_key: &String,
    name: &str,
    email: &str,
    circuit_breaker: &CircuitBreaker,
) -> Result<GatewayUser, GatewayAPIError> {
    let host = host.clone();
    let api_key = api_key.clone();
    let name = name.to_string();
    let email = email.to_string();

    circuit_breaker
        .call(|| async move {
            let client = reqwest::Client::new();
            let payload = CustomerInput {
                name: name.clone(),
                email: email.clone(),
            };
            let resp: Result<reqwest::Response, reqwest::Error> = client
                .post(format!("{host}/v1/customers"))
                .basic_auth(&api_key, None::<&str>)
                .json(&payload)
                .timeout(Duration::from_secs(30))
                .send()
                .await;

            let body = match resp {
                Ok(resp) => {
                    if resp.status().is_success() {
                        resp.json::<CustomerOutput>()
                            .await
                            .map_err(|err| format!("GatewayIntegration.create_customer deserialization: {:?}", err))?
                    } else {
                        error!("GatewayIntegration.create_customer: Stripe return not 2XX");
                        return Err("Stripe return not 2XX".to_string());
                    }
                }
                Err(err) => {
                    error!("GatewayIntegration.create_customer :{:?}", err);
                    return Err(format!("HTTP request failed: {:?}", err));
                }
            };

            let gateway_user: GatewayUser = GatewayUser {
                id: body.id,
                name: body.name,
                email: body.email.unwrap_or_else(|| email.clone()),
            };
            Ok(gateway_user)
        })
        .await
        .map_err(|e| match e {
            CircuitBreakerError::Open => {
                error!("Circuit breaker OPEN: Stripe is unavailable");
                GatewayAPIError::CustomerCreationError
            }
            CircuitBreakerError::CallFailed(msg) => {
                error!("Stripe create_customer failed: {}", msg);
                GatewayAPIError::CustomerCreationError
            }
        })
}

#[derive(Serialize, Deserialize)]
struct PaymentMethod {
    r#type: String,
}

async fn create_payment_method(
    host: &String,
    api_key: &String,
    r#type: StripePaymentMethod,
    circuit_breaker: &CircuitBreaker,
) -> Result<GatewayPaymentMethod, GatewayAPIError> {
    let host = host.clone();
    let api_key = api_key.clone();
    let type_str = r#type.to_string();

    circuit_breaker
        .call(|| async move {
            let client = reqwest::Client::new();
            let payload = PaymentMethod {
                r#type: type_str.clone(),
            };
            let resp: Result<reqwest::Response, reqwest::Error> = client
                .post(format!("{host}/v1/payment_methods"))
                .basic_auth(&api_key, None::<&str>)
                .json(&payload)
                .timeout(Duration::from_secs(30))
                .send()
                .await;

            let body = match resp {
                Ok(resp) => {
                    if resp.status().is_success() {
                        resp.json::<PaymentMethodOutput>()
                            .await
                            .map_err(|err| format!("GatewayIntegration.create_payment_method deserialization: {:?}", err))?
                    } else {
                        error!("GatewayIntegration.create_payment_method: Stripe return not 2XX");
                        return Err("Stripe return not 2XX".to_string());
                    }
                }
                Err(err) => {
                    error!("GatewayIntegration.create_payment_method :{:?}", err);
                    return Err(format!("HTTP request failed: {:?}", err));
                }
            };

            let pm = GatewayPaymentMethod { id: body.id };
            Ok(pm)
        })
        .await
        .map_err(|e| match e {
            CircuitBreakerError::Open => {
                error!("Circuit breaker OPEN: Stripe is unavailable");
                GatewayAPIError::PaymentMethodCreationError
            }
            CircuitBreakerError::CallFailed(msg) => {
                error!("Stripe create_payment_method failed: {}", msg);
                GatewayAPIError::PaymentMethodCreationError
            }
        })
}

#[async_trait::async_trait]
impl GatewayAPI for StripeGateway {
    fn set_id(&mut self, id: uuid::Uuid) -> Result<bool, GatewayAPIError> {
        self.id = Some(id);
        Ok(true)
    }
    fn get_id(&self) -> uuid::Uuid {
        match self.id {
            Some(uid) => uid,
            None => panic!("Trying to get a gateway_id without setting"),
        }
    }
    async fn charge(
        &self,
        amount: Decimal,
        description: &str,
    ) -> Result<GatewayCharge, GatewayAPIError> {
        charge(&self.url, &self.api_key, amount, description, &self.circuit_breaker).await
    }
    async fn create_customer(
        &self,
        name: &str,
        email: &str,
    ) -> Result<GatewayUser, GatewayAPIError> {
        create_customer(&self.url, &self.api_key, name, email, &self.circuit_breaker).await
    }
    async fn create_payment_method(
        &self,
        r#type: &str,
    ) -> Result<GatewayPaymentMethod, GatewayAPIError> {
        let converted_method = StripePaymentMethod::from_str(r#type)
            .map_err(|_| GatewayAPIError::PaymentMethodTransformError)?;
        create_payment_method(&self.url, &self.api_key, converted_method, &self.circuit_breaker).await
    }
}

impl StripeGateway {
    pub fn new() -> Self {
        let config = config::env_var::get_config();
        StripeGateway {
            api_key: config.gateway.stripe.key,
            url: config.gateway.stripe.url,
            id: None,
            circuit_breaker: CircuitBreaker::new("stripe"),
        }
    }
}

impl Default for StripeGateway {
    fn default() -> Self {
        Self::new()
    }
}
