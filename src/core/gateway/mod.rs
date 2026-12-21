use uuid::Uuid;

use crate::core::gateway::circuit_breaker::CircuitBreaker;
use crate::core::gateway::stripe::StripeGateway;

pub mod circuit_breaker;
pub mod stripe;
pub mod stripe_models;

#[derive(sqlx::FromRow)]
pub struct GatewayDAO {
    pub id: Uuid,
    pub name: String,
    pub priority: i32,
}

#[derive(Clone)]
pub struct GatewayMap {
    pub stripe: StripeGateway,
    pub stripe_circuit_breaker: CircuitBreaker,
}
