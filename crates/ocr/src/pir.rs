use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PirError {
    #[error("failed reading OCR model file {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid PIR inference JSON: {0}")]
    Json(String),
    #[error("invalid .pdiparams file: {0}")]
    Params(String),
    #[error("unsupported or invalid PIR operator: {0}")]
    Runtime(String),
}

#[derive(Debug, Clone)]
pub enum TensorData {
    F32(Vec<f32>),
    I64(Vec<i64>),
    Bundle(Vec<Tensor>),
}

#[derive(Debug, Clone)]
pub struct Tensor {
    pub dims: Vec<usize>,
    pub data: TensorData,
}

impl Tensor {
    pub fn from_f32(dims: Vec<usize>, data: Vec<f32>) -> Self {
        Self {
            dims,
            data: TensorData::F32(data),
        }
    }

    pub fn from_i64(dims: Vec<usize>, data: Vec<i64>) -> Self {
        Self {
            dims,
            data: TensorData::I64(data),
        }
    }

    pub fn numel(&self) -> usize {
        self.dims
            .iter()
            .copied()
            .product::<usize>()
            .max(usize::from(self.dims.is_empty()))
    }

    pub fn as_f32(&self) -> Result<&[f32], PirError> {
        match &self.data {
            TensorData::F32(v) => Ok(v),
            _ => Err(PirError::Runtime("expected float32 tensor".to_string())),
        }
    }

    pub fn as_i64(&self) -> Result<&[i64], PirError> {
        match &self.data {
            TensorData::I64(v) => Ok(v),
            _ => Err(PirError::Runtime("expected int64 tensor".to_string())),
        }
    }

    pub fn as_bundle(&self) -> Result<&[Tensor], PirError> {
        match &self.data {
            TensorData::Bundle(v) => Ok(v),
            _ => Err(PirError::Runtime("expected tensor bundle".to_string())),
        }
    }
}

#[derive(Debug, Clone)]
enum CompiledOp {
    Combine {
        inputs: Vec<usize>,
        out: usize,
    },
    Data {
        out: usize,
    },
    Full {
        dims: Vec<usize>,
        val: f64,
        is_int: bool,
        out: usize,
    },
    FullIntArray {
        vals: Vec<i64>,
        out: usize,
    },
    Assign {
        x: usize,
        out: usize,
    },
    Dropout {
        x: usize,
        out: usize,
    },
    Relu {
        x: usize,
        out: usize,
    },
    Sigmoid {
        x: usize,
        out: usize,
    },
    Hardsigmoid {
        x: usize,
        slope: f32,
        offset: f32,
        out: usize,
    },
    Hardswish {
        x: usize,
        out: usize,
    },
    Swish {
        x: usize,
        out: usize,
    },
    Scale {
        x: usize,
        scale: usize,
        bias: f32,
        bias_after_scale: bool,
        out: usize,
    },
    Add {
        a: usize,
        b: usize,
        out: usize,
    },
    Multiply {
        a: usize,
        b: usize,
        out: usize,
    },
    Conv2d {
        x: usize,
        w: usize,
        strides: [usize; 2],
        paddings: [usize; 2],
        dilations: [usize; 2],
        groups: usize,
        out: usize,
    },
    Conv2dTranspose {
        x: usize,
        w: usize,
        strides: [usize; 2],
        paddings: [usize; 2],
        groups: usize,
        out: usize,
    },
    BatchNorm {
        x: usize,
        mean: usize,
        var: usize,
        scale: usize,
        bias: usize,
        eps: f32,
        out: usize,
    },
    LayerNorm {
        x: usize,
        scale: usize,
        bias: usize,
        begin_norm_axis: usize,
        eps: f32,
        out: usize,
    },
    Pool2d {
        x: usize,
        ksize_slot: usize,
        strides: [usize; 2],
        paddings: [usize; 2],
        adaptive: bool,
        global_pooling: bool,
        exclusive: bool,
        is_max: bool,
        out: usize,
    },
    NearestInterp {
        x: usize,
        scale_h: f32,
        scale_w: f32,
        out: usize,
    },
    Reshape {
        x: usize,
        shape_slot: usize,
        out: usize,
    },
    Transpose {
        x: usize,
        perm: Vec<usize>,
        out: usize,
    },
    Flatten {
        x: usize,
        start_axis: usize,
        stop_axis: usize,
        out: usize,
    },
    Squeeze {
        x: usize,
        axes_slot: usize,
        out: usize,
    },
    Shape64 {
        x: usize,
        out: usize,
    },
    Slice {
        x: usize,
        starts_slot: usize,
        ends_slot: usize,
        axes: Vec<i64>,
        decrease_axis: Vec<i64>,
        out: usize,
    },
    Concat {
        bundle_slot: usize,
        axis_slot: usize,
        out: usize,
    },
    Stack {
        bundle_slot: usize,
        axis: usize,
        out: usize,
    },
    Matmul {
        a: usize,
        b: usize,
        transpose_x: bool,
        transpose_y: bool,
        out: usize,
    },
    Softmax {
        x: usize,
        axis: i64,
        out: usize,
    },
    Fetch {
        x: usize,
        out: usize,
    },
}

impl CompiledOp {
    fn input_slots(&self) -> Vec<usize> {
        match self {
            Self::Combine { inputs, .. } => inputs.clone(),
            Self::Data { .. } | Self::Full { .. } | Self::FullIntArray { .. } => Vec::new(),
            Self::Assign { x, .. }
            | Self::Dropout { x, .. }
            | Self::Relu { x, .. }
            | Self::Sigmoid { x, .. }
            | Self::Hardsigmoid { x, .. }
            | Self::Hardswish { x, .. }
            | Self::Swish { x, .. }
            | Self::NearestInterp { x, .. }
            | Self::Transpose { x, .. }
            | Self::Flatten { x, .. }
            | Self::Shape64 { x, .. }
            | Self::Softmax { x, .. }
            | Self::Fetch { x, .. } => vec![*x],
            Self::Scale { x, scale, .. } => vec![*x, *scale],
            Self::Add { a, b, .. } | Self::Multiply { a, b, .. } | Self::Matmul { a, b, .. } => {
                vec![*a, *b]
            }
            Self::Conv2d { x, w, .. } | Self::Conv2dTranspose { x, w, .. } => vec![*x, *w],
            Self::BatchNorm {
                x,
                mean,
                var,
                scale,
                bias,
                ..
            } => vec![*x, *mean, *var, *scale, *bias],
            Self::LayerNorm { x, scale, bias, .. } => vec![*x, *scale, *bias],
            Self::Pool2d { x, ksize_slot, .. } => vec![*x, *ksize_slot],
            Self::Reshape { x, shape_slot, .. } => vec![*x, *shape_slot],
            Self::Squeeze { x, axes_slot, .. } => vec![*x, *axes_slot],
            Self::Slice {
                x,
                starts_slot,
                ends_slot,
                ..
            } => vec![*x, *starts_slot, *ends_slot],
            Self::Concat {
                bundle_slot,
                axis_slot,
                ..
            } => vec![*bundle_slot, *axis_slot],
            Self::Stack { bundle_slot, .. } => vec![*bundle_slot],
        }
    }
}

pub struct PirModel {
    slot_count: usize,
    params: Vec<Option<Tensor>>,
    ops: Vec<CompiledOp>,
    slot_last_use: Vec<usize>,
    fetch_slot: usize,
}

impl PirModel {
    pub fn load(model_dir: &Path) -> Result<Self, PirError> {
        let json_path = model_dir.join("inference.json");
        let params_path = model_dir.join("inference.pdiparams");

        let json_raw = fs::read_to_string(&json_path).map_err(|source| PirError::Io {
            path: json_path.display().to_string(),
            source,
        })?;
        let param_bytes = fs::read(&params_path).map_err(|source| PirError::Io {
            path: params_path.display().to_string(),
            source,
        })?;

        let root: Value =
            serde_json::from_str(&json_raw).map_err(|e| PirError::Json(e.to_string()))?;
        let raw_ops = root["program"]["regions"][0]["blocks"][0]["ops"]
            .as_array()
            .ok_or_else(|| PirError::Json("missing program.regions[0].blocks[0].ops".into()))?;

        let mut p_entries: Vec<(String, usize, Vec<usize>)> = Vec::new();
        let mut max_slot = 0usize;
        let mut compiled = Vec::with_capacity(raw_ops.len());
        let mut fetch_slot = None;

        for op in raw_ops {
            let kind = op["#"]
                .as_str()
                .ok_or_else(|| PirError::Json("op missing # kind".into()))?;

            if kind == "p" {
                let pname = op["A"][3]
                    .as_str()
                    .ok_or_else(|| PirError::Json("parameter op missing name".into()))?
                    .to_string();
                let out_id = op["O"]["%"]
                    .as_u64()
                    .ok_or_else(|| PirError::Json("parameter op missing O.%".into()))?
                    as usize;
                let dims = op["O"]["TT"]["D"][1]
                    .as_array()
                    .ok_or_else(|| PirError::Json("parameter op missing dims".into()))?
                    .iter()
                    .filter_map(|v| v.as_u64().map(|x| x as usize))
                    .collect();
                max_slot = max_slot.max(out_id);
                p_entries.push((pname, out_id, dims));
                continue;
            }

            let ins = parse_inputs(op);
            let outs = parse_outputs(op);
            for &id in ins.iter().chain(outs.iter()) {
                max_slot = max_slot.max(id);
            }
            let out0 = *outs
                .first()
                .ok_or_else(|| PirError::Json(format!("op {kind} missing output")))?;
            let attrs = parse_attr_map(op);

            let cop = match kind {
                "0.combine" => CompiledOp::Combine {
                    inputs: ins,
                    out: out0,
                },
                "1.data" => CompiledOp::Data { out: out0 },
                "1.full" => {
                    let dims = attr_int_list(&attrs, "shape")
                        .into_iter()
                        .map(|d| d.max(0) as usize)
                        .collect();
                    let val = attrs.get("value").and_then(Value::as_f64).unwrap_or(0.0);
                    let dtype = attrs
                        .get("dtype")
                        .and_then(Value::as_str)
                        .unwrap_or("float32");
                    let is_int = dtype == "int32" || dtype == "int64";
                    CompiledOp::Full {
                        dims,
                        val,
                        is_int,
                        out: out0,
                    }
                }
                "1.full_int_array" => {
                    let vals = attr_wrapped_i64_list(&attrs, "value");
                    CompiledOp::FullIntArray { vals, out: out0 }
                }
                "1.assign" => CompiledOp::Assign {
                    x: ins[0],
                    out: out0,
                },
                "1.dropout" => CompiledOp::Dropout {
                    x: ins[0],
                    out: out0,
                },
                "1.relu" => CompiledOp::Relu {
                    x: ins[0],
                    out: out0,
                },
                "1.sigmoid" => CompiledOp::Sigmoid {
                    x: ins[0],
                    out: out0,
                },
                "1.hardsigmoid" => CompiledOp::Hardsigmoid {
                    x: ins[0],
                    slope: attrs
                        .get("slope")
                        .and_then(Value::as_f64)
                        .unwrap_or(1.0 / 6.0) as f32,
                    offset: attrs.get("offset").and_then(Value::as_f64).unwrap_or(0.5) as f32,
                    out: out0,
                },
                "1.hardswish" => CompiledOp::Hardswish {
                    x: ins[0],
                    out: out0,
                },
                "1.swish" => CompiledOp::Swish {
                    x: ins[0],
                    out: out0,
                },
                "1.scale" => CompiledOp::Scale {
                    x: ins[0],
                    scale: ins[1],
                    bias: attrs.get("bias").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                    bias_after_scale: attrs
                        .get("bias_after_scale")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                    out: out0,
                },
                "1.add" => CompiledOp::Add {
                    a: ins[0],
                    b: ins[1],
                    out: out0,
                },
                "1.multiply" => CompiledOp::Multiply {
                    a: ins[0],
                    b: ins[1],
                    out: out0,
                },
                "1.conv2d" | "1.depthwise_conv2d" => {
                    let st = attr_wrapped_i64_list(&attrs, "strides");
                    let pd = attr_wrapped_i64_list(&attrs, "paddings");
                    let dl = attr_wrapped_i64_list(&attrs, "dilations");
                    let groups = attrs.get("groups").and_then(Value::as_i64).unwrap_or(1) as usize;
                    CompiledOp::Conv2d {
                        x: ins[0],
                        w: ins[1],
                        strides: [
                            st.first().copied().unwrap_or(1) as usize,
                            st.get(1).copied().unwrap_or(1) as usize,
                        ],
                        paddings: [
                            pd.first().copied().unwrap_or(0) as usize,
                            pd.get(1).copied().unwrap_or(0) as usize,
                        ],
                        dilations: [
                            dl.first().copied().unwrap_or(1) as usize,
                            dl.get(1).copied().unwrap_or(1) as usize,
                        ],
                        groups: groups.max(1),
                        out: out0,
                    }
                }
                "1.conv2d_transpose" => {
                    let st = attr_wrapped_i64_list(&attrs, "strides");
                    let pd = attr_wrapped_i64_list(&attrs, "paddings");
                    let groups = attrs.get("groups").and_then(Value::as_i64).unwrap_or(1) as usize;
                    CompiledOp::Conv2dTranspose {
                        x: ins[0],
                        w: ins[1],
                        strides: [
                            st.first().copied().unwrap_or(1) as usize,
                            st.get(1).copied().unwrap_or(1) as usize,
                        ],
                        paddings: [
                            pd.first().copied().unwrap_or(0) as usize,
                            pd.get(1).copied().unwrap_or(0) as usize,
                        ],
                        groups: groups.max(1),
                        out: out0,
                    }
                }
                "1.batch_norm_" => CompiledOp::BatchNorm {
                    x: ins[0],
                    mean: ins[1],
                    var: ins[2],
                    scale: ins[3],
                    bias: ins[4],
                    eps: attrs.get("epsilon").and_then(Value::as_f64).unwrap_or(1e-5) as f32,
                    out: out0,
                },
                "1.layer_norm" => CompiledOp::LayerNorm {
                    x: ins[0],
                    scale: ins[1],
                    bias: ins[2],
                    begin_norm_axis: attrs
                        .get("begin_norm_axis")
                        .and_then(Value::as_u64)
                        .unwrap_or(2) as usize,
                    eps: attrs.get("epsilon").and_then(Value::as_f64).unwrap_or(1e-5) as f32,
                    out: out0,
                },
                "1.pool2d" => {
                    let st = attr_wrapped_i64_list(&attrs, "strides");
                    let pd = attr_wrapped_i64_list(&attrs, "paddings");
                    CompiledOp::Pool2d {
                        x: ins[0],
                        ksize_slot: ins[1],
                        strides: [
                            st.first().copied().unwrap_or(1) as usize,
                            st.get(1).copied().unwrap_or(1) as usize,
                        ],
                        paddings: [
                            pd.first().copied().unwrap_or(0) as usize,
                            pd.get(1).copied().unwrap_or(0) as usize,
                        ],
                        adaptive: attrs
                            .get("adaptive")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        global_pooling: attrs
                            .get("global_pooling")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        exclusive: attrs
                            .get("exclusive")
                            .and_then(Value::as_bool)
                            .unwrap_or(true),
                        is_max: attrs.get("pooling_type").and_then(Value::as_str) == Some("max"),
                        out: out0,
                    }
                }
                "1.nearest_interp" => {
                    let sc = attr_wrapped_f64_list(&attrs, "scale");
                    CompiledOp::NearestInterp {
                        x: ins[0],
                        scale_h: sc.first().copied().unwrap_or(2.0) as f32,
                        scale_w: sc.get(1).copied().unwrap_or(2.0) as f32,
                        out: out0,
                    }
                }
                "1.reshape" => CompiledOp::Reshape {
                    x: ins[0],
                    shape_slot: ins[1],
                    out: out0,
                },
                "1.transpose" => {
                    let perm = attr_wrapped_i64_list(&attrs, "perm")
                        .into_iter()
                        .map(|d| d as usize)
                        .collect();
                    CompiledOp::Transpose {
                        x: ins[0],
                        perm,
                        out: out0,
                    }
                }
                "1.flatten" => CompiledOp::Flatten {
                    x: ins[0],
                    start_axis: attrs.get("start_axis").and_then(Value::as_u64).unwrap_or(0)
                        as usize,
                    stop_axis: attrs.get("stop_axis").and_then(Value::as_u64).unwrap_or(0) as usize,
                    out: out0,
                },
                "1.squeeze" => CompiledOp::Squeeze {
                    x: ins[0],
                    axes_slot: ins[1],
                    out: out0,
                },
                "1.shape64" => CompiledOp::Shape64 {
                    x: ins[0],
                    out: out0,
                },
                "1.slice" => CompiledOp::Slice {
                    x: ins[0],
                    starts_slot: ins[1],
                    ends_slot: ins[2],
                    axes: attr_wrapped_i64_list(&attrs, "axes"),
                    decrease_axis: attr_wrapped_i64_list(&attrs, "decrease_axis"),
                    out: out0,
                },
                "1.concat" => CompiledOp::Concat {
                    bundle_slot: ins[0],
                    axis_slot: ins[1],
                    out: out0,
                },
                "1.stack" => CompiledOp::Stack {
                    bundle_slot: ins[0],
                    axis: attrs.get("axis").and_then(Value::as_u64).unwrap_or(0) as usize,
                    out: out0,
                },
                "1.matmul" => CompiledOp::Matmul {
                    a: ins[0],
                    b: ins[1],
                    transpose_x: attrs
                        .get("transpose_x")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    transpose_y: attrs
                        .get("transpose_y")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    out: out0,
                },
                "1.softmax" => CompiledOp::Softmax {
                    x: ins[0],
                    axis: attrs.get("axis").and_then(Value::as_i64).unwrap_or(-1),
                    out: out0,
                },
                "1.fetch" => {
                    fetch_slot = Some(out0);
                    CompiledOp::Fetch {
                        x: ins[0],
                        out: out0,
                    }
                }
                other => {
                    return Err(PirError::Json(format!("unsupported PIR op '{other}'")));
                }
            };
            compiled.push(cop);
        }

        // Paddle writes `.pdiparams` blobs sorted alphabetically by parameter name.
        p_entries.sort_by(|a, b| a.0.cmp(&b.0));
        let blobs = parse_pdiparams(&param_bytes)?;
        if blobs.len() != p_entries.len() {
            return Err(PirError::Params(format!(
                "parameter count mismatch: json={}, pdiparams={}",
                p_entries.len(),
                blobs.len()
            )));
        }

        let mut params = vec![None; max_slot + 1];
        for ((name, slot, expected_dims), blob) in p_entries.into_iter().zip(blobs) {
            if !expected_dims.is_empty() && expected_dims != blob.dims {
                return Err(PirError::Params(format!(
                    "shape mismatch for parameter {name}: json={expected_dims:?} blob={:?}",
                    blob.dims
                )));
            }
            params[slot] = Some(Tensor::from_f32(blob.dims, blob.data));
        }

        let mut slot_last_use = vec![usize::MAX; max_slot + 1];
        for (op_idx, op) in compiled.iter().enumerate() {
            for id in op.input_slots() {
                if id < slot_last_use.len() {
                    slot_last_use[id] = op_idx;
                }
            }
        }

        Ok(Self {
            slot_count: max_slot + 1,
            params,
            ops: compiled,
            slot_last_use,
            fetch_slot: fetch_slot.ok_or_else(|| PirError::Json("missing 1.fetch op".into()))?,
        })
    }

    pub fn forward(&self, input: Tensor) -> Result<Tensor, PirError> {
        self.forward_with_mt(input, true)
    }

    pub fn forward_single_thread(&self, input: Tensor) -> Result<Tensor, PirError> {
        self.forward_with_mt(input, false)
    }

    fn forward_with_mt(&self, input: Tensor, allow_mt: bool) -> Result<Tensor, PirError> {
        let mut slots: Vec<Option<Tensor>> = vec![None; self.slot_count];
        let mut data_opt = Some(input);

        for (op_idx, op) in self.ops.iter().enumerate() {
            match op {
                CompiledOp::Combine { inputs, out } => {
                    let mut list = Vec::with_capacity(inputs.len());
                    for &id in inputs {
                        list.push(get_slot(&slots, &self.params, id)?.clone());
                    }
                    slots[*out] = Some(Tensor {
                        dims: vec![list.len()],
                        data: TensorData::Bundle(list),
                    });
                }
                CompiledOp::Data { out } => {
                    slots[*out] = data_opt.take();
                }
                CompiledOp::Full {
                    dims,
                    val,
                    is_int,
                    out,
                } => {
                    let n = dims.iter().copied().product::<usize>().max(1);
                    slots[*out] = Some(if *is_int {
                        Tensor::from_i64(dims.clone(), vec![*val as i64; n])
                    } else {
                        Tensor::from_f32(dims.clone(), vec![*val as f32; n])
                    });
                }
                CompiledOp::FullIntArray { vals, out } => {
                    slots[*out] = Some(Tensor::from_i64(vec![vals.len()], vals.clone()));
                }
                CompiledOp::Assign { x, out } | CompiledOp::Dropout { x, out } => {
                    slots[*out] = Some(get_slot(&slots, &self.params, *x)?.clone());
                }
                CompiledOp::Relu { x, out } => {
                    let t = get_slot(&slots, &self.params, *x)?;
                    let src = t.as_f32()?;
                    let data = src.iter().map(|&v| v.max(0.0)).collect();
                    slots[*out] = Some(Tensor::from_f32(t.dims.clone(), data));
                }
                CompiledOp::Sigmoid { x, out } => {
                    let t = get_slot(&slots, &self.params, *x)?;
                    let src = t.as_f32()?;
                    let data = src.iter().map(|&v| 1.0 / (1.0 + (-v).exp())).collect();
                    slots[*out] = Some(Tensor::from_f32(t.dims.clone(), data));
                }
                CompiledOp::Hardsigmoid {
                    x,
                    slope,
                    offset,
                    out,
                } => {
                    let t = get_slot(&slots, &self.params, *x)?;
                    let src = t.as_f32()?;
                    let s = *slope;
                    let off = *offset;
                    let data = src.iter().map(|&v| (v * s + off).clamp(0.0, 1.0)).collect();
                    slots[*out] = Some(Tensor::from_f32(t.dims.clone(), data));
                }
                CompiledOp::Hardswish { x, out } => {
                    let t = get_slot(&slots, &self.params, *x)?;
                    let src = t.as_f32()?;
                    let data = src
                        .iter()
                        .map(|&v| v * ((v + 3.0).clamp(0.0, 6.0) / 6.0))
                        .collect();
                    slots[*out] = Some(Tensor::from_f32(t.dims.clone(), data));
                }
                CompiledOp::Swish { x, out } => {
                    let t = get_slot(&slots, &self.params, *x)?;
                    let src = t.as_f32()?;
                    let data = src.iter().map(|&v| v / (1.0 + (-v).exp())).collect();
                    slots[*out] = Some(Tensor::from_f32(t.dims.clone(), data));
                }
                CompiledOp::Scale {
                    x,
                    scale,
                    bias,
                    bias_after_scale,
                    out,
                } => {
                    let t = get_slot(&slots, &self.params, *x)?;
                    let s = *get_slot(&slots, &self.params, *scale)?
                        .as_f32()?
                        .first()
                        .ok_or_else(|| PirError::Runtime("empty scale tensor".into()))?;
                    let b = *bias;
                    let data = t
                        .as_f32()?
                        .iter()
                        .map(|&v| {
                            if *bias_after_scale {
                                v * s + b
                            } else {
                                (v + b) * s
                            }
                        })
                        .collect();
                    slots[*out] = Some(Tensor::from_f32(t.dims.clone(), data));
                }
                CompiledOp::Add { a, b, out } => {
                    slots[*out] = Some(broadcast_binary(
                        get_slot(&slots, &self.params, *a)?,
                        get_slot(&slots, &self.params, *b)?,
                        |x, y| x + y,
                    )?);
                }
                CompiledOp::Multiply { a, b, out } => {
                    slots[*out] = Some(broadcast_binary(
                        get_slot(&slots, &self.params, *a)?,
                        get_slot(&slots, &self.params, *b)?,
                        |x, y| x * y,
                    )?);
                }
                CompiledOp::Conv2d {
                    x,
                    w,
                    strides,
                    paddings,
                    dilations,
                    groups,
                    out,
                } => {
                    slots[*out] = Some(op_conv2d(
                        get_slot(&slots, &self.params, *x)?,
                        get_slot(&slots, &self.params, *w)?,
                        *strides,
                        *paddings,
                        *dilations,
                        *groups,
                        allow_mt,
                    )?);
                }
                CompiledOp::Conv2dTranspose {
                    x,
                    w,
                    strides,
                    paddings,
                    groups,
                    out,
                } => {
                    slots[*out] = Some(op_conv2d_transpose(
                        get_slot(&slots, &self.params, *x)?,
                        get_slot(&slots, &self.params, *w)?,
                        *strides,
                        *paddings,
                        *groups,
                    )?);
                }
                CompiledOp::BatchNorm {
                    x,
                    mean,
                    var,
                    scale,
                    bias,
                    eps,
                    out,
                } => {
                    slots[*out] = Some(op_batch_norm(
                        get_slot(&slots, &self.params, *x)?,
                        get_slot(&slots, &self.params, *mean)?,
                        get_slot(&slots, &self.params, *var)?,
                        get_slot(&slots, &self.params, *scale)?,
                        get_slot(&slots, &self.params, *bias)?,
                        *eps,
                    )?);
                }
                CompiledOp::LayerNorm {
                    x,
                    scale,
                    bias,
                    begin_norm_axis,
                    eps,
                    out,
                } => {
                    slots[*out] = Some(op_layer_norm(
                        get_slot(&slots, &self.params, *x)?,
                        get_slot(&slots, &self.params, *scale)?,
                        get_slot(&slots, &self.params, *bias)?,
                        *begin_norm_axis,
                        *eps,
                    )?);
                }
                CompiledOp::Pool2d {
                    x,
                    ksize_slot,
                    strides,
                    paddings,
                    adaptive,
                    global_pooling,
                    exclusive,
                    is_max,
                    out,
                } => {
                    slots[*out] = Some(op_pool2d(
                        get_slot(&slots, &self.params, *x)?,
                        get_slot(&slots, &self.params, *ksize_slot)?,
                        *strides,
                        *paddings,
                        *adaptive,
                        *global_pooling,
                        *exclusive,
                        *is_max,
                    )?);
                }
                CompiledOp::NearestInterp {
                    x,
                    scale_h,
                    scale_w,
                    out,
                } => {
                    slots[*out] = Some(op_nearest_interp(
                        get_slot(&slots, &self.params, *x)?,
                        *scale_h,
                        *scale_w,
                    )?);
                }
                CompiledOp::Reshape { x, shape_slot, out } => {
                    slots[*out] = Some(op_reshape(
                        get_slot(&slots, &self.params, *x)?,
                        get_slot(&slots, &self.params, *shape_slot)?,
                    )?);
                }
                CompiledOp::Transpose { x, perm, out } => {
                    slots[*out] = Some(op_transpose(get_slot(&slots, &self.params, *x)?, perm)?);
                }
                CompiledOp::Flatten {
                    x,
                    start_axis,
                    stop_axis,
                    out,
                } => {
                    slots[*out] = Some(op_flatten(
                        get_slot(&slots, &self.params, *x)?,
                        *start_axis,
                        *stop_axis,
                    )?);
                }
                CompiledOp::Squeeze { x, axes_slot, out } => {
                    slots[*out] = Some(op_squeeze(
                        get_slot(&slots, &self.params, *x)?,
                        get_slot(&slots, &self.params, *axes_slot)?,
                    )?);
                }
                CompiledOp::Shape64 { x, out } => {
                    let t = get_slot(&slots, &self.params, *x)?;
                    let dims_i64 = t.dims.iter().map(|&d| d as i64).collect::<Vec<_>>();
                    slots[*out] = Some(Tensor::from_i64(vec![dims_i64.len()], dims_i64));
                }
                CompiledOp::Slice {
                    x,
                    starts_slot,
                    ends_slot,
                    axes,
                    decrease_axis,
                    out,
                } => {
                    slots[*out] = Some(op_slice(
                        get_slot(&slots, &self.params, *x)?,
                        get_slot(&slots, &self.params, *starts_slot)?,
                        get_slot(&slots, &self.params, *ends_slot)?,
                        axes,
                        decrease_axis,
                    )?);
                }
                CompiledOp::Concat {
                    bundle_slot,
                    axis_slot,
                    out,
                } => {
                    slots[*out] = Some(op_concat(
                        get_slot(&slots, &self.params, *bundle_slot)?,
                        get_slot(&slots, &self.params, *axis_slot)?,
                    )?);
                }
                CompiledOp::Stack {
                    bundle_slot,
                    axis,
                    out,
                } => {
                    slots[*out] = Some(op_stack(
                        get_slot(&slots, &self.params, *bundle_slot)?,
                        *axis,
                    )?);
                }
                CompiledOp::Matmul {
                    a,
                    b,
                    transpose_x,
                    transpose_y,
                    out,
                } => {
                    slots[*out] = Some(op_matmul(
                        get_slot(&slots, &self.params, *a)?,
                        get_slot(&slots, &self.params, *b)?,
                        *transpose_x,
                        *transpose_y,
                        allow_mt,
                    )?);
                }
                CompiledOp::Softmax { x, axis, out } => {
                    slots[*out] = Some(op_softmax(get_slot(&slots, &self.params, *x)?, *axis)?);
                }
                CompiledOp::Fetch { x, out } => {
                    slots[*out] = Some(get_slot(&slots, &self.params, *x)?.clone());
                }
            }

            // Free transient activation buffers immediately after their last consumer.
            for id in op.input_slots() {
                if id != self.fetch_slot && self.slot_last_use.get(id).copied() == Some(op_idx) {
                    slots[id] = None;
                }
            }
        }

        slots[self.fetch_slot]
            .take()
            .ok_or_else(|| PirError::Runtime("missing fetch output".into()))
    }
}

fn get_slot<'a>(
    slots: &'a [Option<Tensor>],
    params: &'a [Option<Tensor>],
    id: usize,
) -> Result<&'a Tensor, PirError> {
    slots
        .get(id)
        .and_then(|s| s.as_ref())
        .or_else(|| params.get(id).and_then(|s| s.as_ref()))
        .ok_or_else(|| PirError::Runtime(format!("uninitialized value slot %{id}")))
}

fn parse_inputs(op: &Value) -> Vec<usize> {
    op.get("I")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.get("%").and_then(Value::as_u64).map(|id| id as usize))
                .collect()
        })
        .unwrap_or_default()
}

fn parse_outputs(op: &Value) -> Vec<usize> {
    match op.get("O") {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| v.get("%").and_then(Value::as_u64).map(|id| id as usize))
            .collect(),
        Some(Value::Object(obj)) => obj
            .get("%")
            .and_then(Value::as_u64)
            .map(|id| vec![id as usize])
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn parse_attr_map(op: &Value) -> HashMap<String, Value> {
    let mut map = HashMap::new();
    if let Some(arr) = op.get("A").and_then(Value::as_array) {
        for item in arr {
            if let (Some(name), Some(val)) =
                (item.get("N").and_then(Value::as_str), item.pointer("/AT/D"))
            {
                map.insert(name.to_string(), val.clone());
            }
        }
    }
    map
}

fn attr_int_list(map: &HashMap<String, Value>, key: &str) -> Vec<i64> {
    map.get(key)
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default()
}

fn attr_wrapped_i64_list(map: &HashMap<String, Value>, key: &str) -> Vec<i64> {
    map.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.get("D").and_then(Value::as_i64).or_else(|| v.as_i64()))
                .collect()
        })
        .unwrap_or_default()
}

fn attr_wrapped_f64_list(map: &HashMap<String, Value>, key: &str) -> Vec<f64> {
    map.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.get("D").and_then(Value::as_f64).or_else(|| v.as_f64()))
                .collect()
        })
        .unwrap_or_default()
}

struct ParamBlob {
    dims: Vec<usize>,
    data: Vec<f32>,
}

fn parse_pdiparams(bytes: &[u8]) -> Result<Vec<ParamBlob>, PirError> {
    let mut pos = 0usize;
    let mut out = Vec::new();
    while pos < bytes.len() {
        if pos + 20 > bytes.len() {
            return Err(PirError::Params("truncated tensor header".into()));
        }
        pos += 4; // version
        let lod_level = u64::from_le_bytes(bytes[pos..pos + 8].try_into().unwrap());
        pos += 8;
        if lod_level != 0 {
            return Err(PirError::Params(format!(
                "unsupported lod_level {lod_level}"
            )));
        }
        pos += 4; // tensor version
        let pb_len = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        if pos + pb_len > bytes.len() {
            return Err(PirError::Params("truncated TensorDesc protobuf".into()));
        }
        let pb = &bytes[pos..pos + pb_len];
        pos += pb_len;

        let (dtype, dims) = parse_tensor_desc_pb(pb)?;
        if dtype != 5 {
            return Err(PirError::Params(format!(
                "unsupported tensor dtype {dtype}"
            )));
        }
        let numel: usize = dims.iter().copied().product::<usize>().max(1);
        let byte_len = numel * 4;
        if pos + byte_len > bytes.len() {
            return Err(PirError::Params("truncated f32 tensor payload".into()));
        }
        let mut data = Vec::with_capacity(numel);
        let (chunks, _) = bytes[pos..pos + byte_len].as_chunks::<4>();
        for &chunk in chunks {
            data.push(f32::from_le_bytes(chunk));
        }
        pos += byte_len;
        out.push(ParamBlob { dims, data });
    }
    Ok(out)
}

fn parse_tensor_desc_pb(pb: &[u8]) -> Result<(u64, Vec<usize>), PirError> {
    let mut i = 0usize;
    let mut dtype = 5u64;
    let mut dims = Vec::new();
    while i < pb.len() {
        let tag = read_varint(pb, &mut i)?;
        let field = tag >> 3;
        let wire = tag & 7;
        match wire {
            0 => {
                let v = read_varint(pb, &mut i)?;
                if field == 1 {
                    dtype = v;
                } else if field == 2 {
                    dims.push(v as usize);
                }
            }
            2 => {
                let len = read_varint(pb, &mut i)? as usize;
                let end = (i + len).min(pb.len());
                if field == 2 {
                    while i < end {
                        dims.push(read_varint(pb, &mut i)? as usize);
                    }
                } else {
                    i = end;
                }
            }
            _ => return Err(PirError::Params(format!("unexpected wire type {wire}"))),
        }
    }
    Ok((dtype, dims))
}

fn read_varint(buf: &[u8], idx: &mut usize) -> Result<u64, PirError> {
    let mut val = 0u64;
    let mut shift = 0u32;
    while *idx < buf.len() {
        let b = buf[*idx];
        *idx += 1;
        val |= u64::from(b & 0x7f) << shift;
        if (b & 0x80) == 0 {
            return Ok(val);
        }
        shift += 7;
    }
    Err(PirError::Params("unterminated varint".into()))
}

fn broadcast_binary(
    a: &Tensor,
    b: &Tensor,
    f: impl Fn(f32, f32) -> f32,
) -> Result<Tensor, PirError> {
    let ad = a.as_f32()?;
    let bd = b.as_f32()?;

    // Fast path 1: identical shape
    if a.dims == b.dims {
        let out = ad.iter().zip(bd.iter()).map(|(&x, &y)| f(x, y)).collect();
        return Ok(Tensor::from_f32(a.dims.clone(), out));
    }

    // Fast path 2: right-hand scalar
    if bd.len() == 1 {
        let bv = bd[0];
        let out = ad.iter().map(|&x| f(x, bv)).collect();
        return Ok(Tensor::from_f32(a.dims.clone(), out));
    }

    // Fast path 3: NCHW + [1, C, 1, 1] channel broadcast
    if a.dims.len() == 4 && b.dims == [1, a.dims[1], 1, 1] {
        let (n, c, h, w) = (a.dims[0], a.dims[1], a.dims[2], a.dims[3]);
        let hw = h * w;
        let mut out = vec![0.0f32; ad.len()];
        for batch in 0..n {
            for (ch, &bv) in bd.iter().enumerate().take(c) {
                let off = (batch * c + ch) * hw;
                for p in 0..hw {
                    out[off + p] = f(ad[off + p], bv);
                }
            }
        }
        return Ok(Tensor::from_f32(a.dims.clone(), out));
    }

    // General right-aligned NumPy broadcasting
    let rank = a.dims.len().max(b.dims.len());
    let mut out_dims = vec![1usize; rank];
    let mut a_pad = vec![1usize; rank];
    let mut b_pad = vec![1usize; rank];
    for (i, &d) in a.dims.iter().rev().enumerate() {
        a_pad[rank - 1 - i] = d;
    }
    for (i, &d) in b.dims.iter().rev().enumerate() {
        b_pad[rank - 1 - i] = d;
    }
    for i in 0..rank {
        if a_pad[i] == b_pad[i] {
            out_dims[i] = a_pad[i];
        } else if a_pad[i] == 1 {
            out_dims[i] = b_pad[i];
        } else if b_pad[i] == 1 {
            out_dims[i] = a_pad[i];
        } else {
            return Err(PirError::Runtime(format!(
                "incompatible broadcast shapes {:?} and {:?}",
                a.dims, b.dims
            )));
        }
    }

    let a_strides = compute_broadcast_strides(&a_pad, &out_dims);
    let b_strides = compute_broadcast_strides(&b_pad, &out_dims);
    let total = out_dims.iter().copied().product::<usize>().max(1);
    let mut out = Vec::with_capacity(total);
    let mut coords = vec![0usize; rank];
    for _ in 0..total {
        let mut ia = 0usize;
        let mut ib = 0usize;
        for ax in 0..rank {
            ia += coords[ax] * a_strides[ax];
            ib += coords[ax] * b_strides[ax];
        }
        out.push(f(ad[ia], bd[ib]));
        for ax in (0..rank).rev() {
            coords[ax] += 1;
            if coords[ax] < out_dims[ax] {
                break;
            }
            coords[ax] = 0;
        }
    }
    Ok(Tensor::from_f32(out_dims, out))
}

fn compute_broadcast_strides(src_pad: &[usize], out_dims: &[usize]) -> Vec<usize> {
    let rank = out_dims.len();
    let mut raw = vec![0usize; rank];
    let mut stride = 1usize;
    for i in (0..rank).rev() {
        raw[i] = if src_pad[i] == 1 { 0 } else { stride };
        stride *= src_pad[i];
    }
    raw
}

fn op_batch_norm(
    x: &Tensor,
    mean: &Tensor,
    var: &Tensor,
    scale: &Tensor,
    bias: &Tensor,
    eps: f32,
) -> Result<Tensor, PirError> {
    if x.dims.len() != 4 {
        return Err(PirError::Runtime(format!(
            "batch_norm expects 4D NCHW tensor, got {:?}",
            x.dims
        )));
    }
    let (n, c, h, w) = (x.dims[0], x.dims[1], x.dims[2], x.dims[3]);
    let hw = h * w;
    let xd = x.as_f32()?;
    let md = mean.as_f32()?;
    let vd = var.as_f32()?;
    let sd = scale.as_f32()?;
    let bd = bias.as_f32()?;

    let mut mult = Vec::with_capacity(c);
    let mut shift = Vec::with_capacity(c);
    for ch in 0..c {
        let a = sd[ch] / (vd[ch] + eps).sqrt();
        let b = bd[ch] - md[ch] * a;
        mult.push(a);
        shift.push(b);
    }

    let mut out = vec![0.0f32; xd.len()];
    for batch in 0..n {
        for ch in 0..c {
            let a = mult[ch];
            let b = shift[ch];
            let off = (batch * c + ch) * hw;
            for idx in 0..hw {
                out[off + idx] = xd[off + idx] * a + b;
            }
        }
    }
    Ok(Tensor::from_f32(x.dims.clone(), out))
}

fn op_layer_norm(
    x: &Tensor,
    scale: &Tensor,
    bias: &Tensor,
    begin_norm_axis: usize,
    eps: f32,
) -> Result<Tensor, PirError> {
    let xd = x.as_f32()?;
    let sd = scale.as_f32()?;
    let bd = bias.as_f32()?;
    let outer: usize = x.dims[..begin_norm_axis]
        .iter()
        .copied()
        .product::<usize>()
        .max(1);
    let inner: usize = x.dims[begin_norm_axis..]
        .iter()
        .copied()
        .product::<usize>()
        .max(1);
    let inv_n = 1.0 / (inner as f32);

    let mut out = vec![0.0f32; xd.len()];
    for o in 0..outer {
        let slice = &xd[o * inner..(o + 1) * inner];
        let mean: f32 = slice.iter().sum::<f32>() * inv_n;
        let var: f32 = slice.iter().map(|&v| (v - mean) * (v - mean)).sum::<f32>() * inv_n;
        let inv_std = 1.0 / (var + eps).sqrt();
        let dst = &mut out[o * inner..(o + 1) * inner];
        for i in 0..inner {
            dst[i] = (slice[i] - mean) * inv_std * sd[i] + bd[i];
        }
    }
    Ok(Tensor::from_f32(x.dims.clone(), out))
}

fn op_conv2d(
    x: &Tensor,
    w: &Tensor,
    strides: [usize; 2],
    paddings: [usize; 2],
    dilations: [usize; 2],
    groups: usize,
    allow_mt: bool,
) -> Result<Tensor, PirError> {
    let xd = x.as_f32()?;
    let wd = w.as_f32()?;
    let (n, c_in, in_h, in_w) = (x.dims[0], x.dims[1], x.dims[2], x.dims[3]);
    let (c_out, c_per_g, kh, kw) = (w.dims[0], w.dims[1], w.dims[2], w.dims[3]);
    let (sh, sw) = (strides[0], strides[1]);
    let (ph, pw) = (paddings[0], paddings[1]);
    let (dh, dw) = (dilations[0], dilations[1]);

    let eff_kh = dh * (kh - 1) + 1;
    let eff_kw = dw * (kw - 1) + 1;
    let out_h = (in_h + 2 * ph - eff_kh) / sh + 1;
    let out_w = (in_w + 2 * pw - eff_kw) / sw + 1;
    let out_hw = out_h * out_w;

    // Fast path 1: depthwise convolution (groups == c_in == c_out)
    if groups == c_in && groups == c_out && c_per_g == 1 {
        let mut out = vec![0.0f32; n * c_out * out_hw];
        let in_hw = in_h * in_w;
        for batch in 0..n {
            for ch in 0..c_out {
                let x_ch = &xd[(batch * c_in + ch) * in_hw..(batch * c_in + ch + 1) * in_hw];
                let w_ch = &wd[ch * kh * kw..(ch + 1) * kh * kw];
                let out_ch =
                    &mut out[(batch * c_out + ch) * out_hw..(batch * c_out + ch + 1) * out_hw];
                for oy in 0..out_h {
                    let iy_base = oy as isize * sh as isize - ph as isize;
                    for ox in 0..out_w {
                        let ix_base = ox as isize * sw as isize - pw as isize;
                        let mut acc = 0.0f32;
                        for ky in 0..kh {
                            let iy = iy_base + (ky * dh) as isize;
                            if iy < 0 || iy >= in_h as isize {
                                continue;
                            }
                            let row_off = iy as usize * in_w;
                            let w_row = &w_ch[ky * kw..(ky + 1) * kw];
                            for (kx, &wv) in w_row.iter().enumerate().take(kw) {
                                let ix = ix_base + (kx * dw) as isize;
                                if ix >= 0 && ix < in_w as isize {
                                    acc += x_ch[row_off + ix as usize] * wv;
                                }
                            }
                        }
                        out_ch[oy * out_w + ox] = acc;
                    }
                }
            }
        }
        return Ok(Tensor::from_f32(vec![n, c_out, out_h, out_w], out));
    }

    // Fast path 2: pointwise 1x1 conv with stride 1 and padding 0 (no im2col needed!)
    if groups == 1 && kh == 1 && kw == 1 && sh == 1 && sw == 1 && ph == 0 && pw == 0 {
        let mut out = vec![0.0f32; n * c_out * out_hw];
        for batch in 0..n {
            let x_b = &xd[batch * c_in * out_hw..(batch + 1) * c_in * out_hw];
            let o_b = &mut out[batch * c_out * out_hw..(batch + 1) * c_out * out_hw];
            sgemm_row_major(c_out, c_in, out_hw, wd, x_b, o_b, allow_mt);
        }
        return Ok(Tensor::from_f32(vec![n, c_out, out_h, out_w], out));
    }

    // General grouped conv via im2col + sgemm
    let out_per_g = c_out / groups;
    let col_rows = c_per_g * kh * kw;
    let mut out = vec![0.0f32; n * c_out * out_hw];
    let mut col = vec![0.0f32; col_rows * out_hw];
    let in_hw = in_h * in_w;

    for batch in 0..n {
        for g in 0..groups {
            // Fill im2col matrix [col_rows, out_hw]
            let mut r = 0usize;
            for ci_local in 0..c_per_g {
                let ci = g * c_per_g + ci_local;
                let x_ch = &xd[(batch * c_in + ci) * in_hw..(batch * c_in + ci + 1) * in_hw];
                for ky in 0..kh {
                    for kx in 0..kw {
                        let dst_row = &mut col[r * out_hw..(r + 1) * out_hw];
                        for oy in 0..out_h {
                            let iy = oy as isize * sh as isize - ph as isize + (ky * dh) as isize;
                            let out_row = &mut dst_row[oy * out_w..(oy + 1) * out_w];
                            if iy < 0 || iy >= in_h as isize {
                                out_row.fill(0.0);
                            } else {
                                let src_row = &x_ch[iy as usize * in_w..(iy as usize + 1) * in_w];
                                for (ox, slot) in out_row.iter_mut().enumerate().take(out_w) {
                                    let ix = ox as isize * sw as isize - pw as isize
                                        + (kx * dw) as isize;
                                    *slot = if ix >= 0 && ix < in_w as isize {
                                        src_row[ix as usize]
                                    } else {
                                        0.0
                                    };
                                }
                            }
                        }
                        r += 1;
                    }
                }
            }
            let w_g = &wd[g * out_per_g * col_rows..(g + 1) * out_per_g * col_rows];
            let o_g = &mut out[(batch * c_out + g * out_per_g) * out_hw
                ..(batch * c_out + (g + 1) * out_per_g) * out_hw];
            sgemm_row_major(out_per_g, col_rows, out_hw, w_g, &col, o_g, allow_mt);
        }
    }

    Ok(Tensor::from_f32(vec![n, c_out, out_h, out_w], out))
}

/// Computes C[M, N] = A[M, K] * B[K, N] in row-major order.
/// Uses L1 cache column blocking (NC=256) + 4-row unrolling + adaptive multithreading.
fn sgemm_row_major(
    m: usize,
    k: usize,
    n: usize,
    a: &[f32],
    b: &[f32],
    c: &mut [f32],
    allow_mt: bool,
) {
    let ops = m * k * n;
    if allow_mt && ops >= 1_500_000 && m >= 8 {
        // OCR runs in the background; keep one compute thread available for
        // the interactive UI even on small machines.
        let threads = 1;
        let chunk_rows = m.div_ceil(threads).max(4);
        std::thread::scope(|s| {
            for (chunk_idx, c_chunk) in c.chunks_mut(chunk_rows * n).enumerate() {
                let row_start = chunk_idx * chunk_rows;
                let rows = c_chunk.len() / n;
                let a_chunk = &a[row_start * k..(row_start + rows) * k];
                s.spawn(move || {
                    sgemm_inner_rows(rows, k, n, a_chunk, b, c_chunk);
                });
            }
        });
    } else {
        sgemm_inner_rows(m, k, n, a, b, c);
    }
}

fn sgemm_inner_rows(m: usize, k: usize, n: usize, a: &[f32], b: &[f32], c: &mut [f32]) {
    c.fill(0.0);
    // Block across columns (NC=256 f32s = 1 KB per row) so c0..c3 & b_tile fit inside L1 cache!
    const NC: usize = 256;
    const KC: usize = 64;
    let mut row = 0usize;
    while row + 4 <= m {
        let a0 = &a[row * k..(row + 1) * k];
        let a1 = &a[(row + 1) * k..(row + 2) * k];
        let a2 = &a[(row + 2) * k..(row + 3) * k];
        let a3 = &a[(row + 3) * k..(row + 4) * k];
        let (c0_full, rest) = c[row * n..(row + 4) * n].split_at_mut(n);
        let (c1_full, rest) = rest.split_at_mut(n);
        let (c2_full, c3_full) = rest.split_at_mut(n);

        let mut col0 = 0usize;
        while col0 < n {
            let col1 = (col0 + NC).min(n);
            let c0 = &mut c0_full[col0..col1];
            let c1 = &mut c1_full[col0..col1];
            let c2 = &mut c2_full[col0..col1];
            let c3 = &mut c3_full[col0..col1];

            let mut kk0 = 0usize;
            while kk0 < k {
                let kk1 = (kk0 + KC).min(k);
                for kk in kk0..kk1 {
                    let av0 = a0[kk];
                    let av1 = a1[kk];
                    let av2 = a2[kk];
                    let av3 = a3[kk];
                    let b_slice = &b[kk * n + col0..kk * n + col1];
                    for ((d0, d1), ((d2, d3), &bv)) in c0
                        .iter_mut()
                        .zip(c1.iter_mut())
                        .zip(c2.iter_mut().zip(c3.iter_mut()).zip(b_slice.iter()))
                    {
                        *d0 += av0 * bv;
                        *d1 += av1 * bv;
                        *d2 += av2 * bv;
                        *d3 += av3 * bv;
                    }
                }
                kk0 = kk1;
            }
            col0 = col1;
        }
        row += 4;
    }
    while row < m {
        let a_row = &a[row * k..(row + 1) * k];
        let c_row = &mut c[row * n..(row + 1) * n];
        let mut col0 = 0usize;
        while col0 < n {
            let col1 = (col0 + NC).min(n);
            let c_sub = &mut c_row[col0..col1];
            for (kk, &av) in a_row.iter().enumerate() {
                let b_slice = &b[kk * n + col0..kk * n + col1];
                for (d, &bv) in c_sub.iter_mut().zip(b_slice.iter()) {
                    *d += av * bv;
                }
            }
            col0 = col1;
        }
        row += 1;
    }
}

fn op_conv2d_transpose(
    x: &Tensor,
    w: &Tensor,
    strides: [usize; 2],
    paddings: [usize; 2],
    groups: usize,
) -> Result<Tensor, PirError> {
    let xd = x.as_f32()?;
    let wd = w.as_f32()?;
    let (n, c_in, in_h, in_w) = (x.dims[0], x.dims[1], x.dims[2], x.dims[3]);
    let (c_out_per_g, kh, kw) = (w.dims[1], w.dims[2], w.dims[3]);
    let c_out = c_out_per_g * groups;
    let c_in_per_g = c_in / groups;
    let (sh, sw) = (strides[0], strides[1]);
    let (ph, pw) = (paddings[0], paddings[1]);

    let out_h = (in_h - 1) * sh + kh - 2 * ph;
    let out_w = (in_w - 1) * sw + kw - 2 * pw;
    let in_hw = in_h * in_w;
    let out_hw = out_h * out_w;
    let mut out = vec![0.0f32; n * c_out * out_hw];

    for batch in 0..n {
        for g in 0..groups {
            for ci_local in 0..c_in_per_g {
                let ci = g * c_in_per_g + ci_local;
                let x_ch = &xd[(batch * c_in + ci) * in_hw..(batch * c_in + ci + 1) * in_hw];
                for co_local in 0..c_out_per_g {
                    let co = g * c_out_per_g + co_local;
                    let w_blk = &wd[(ci * c_out_per_g + co_local) * kh * kw
                        ..(ci * c_out_per_g + co_local + 1) * kh * kw];
                    let o_ch =
                        &mut out[(batch * c_out + co) * out_hw..(batch * c_out + co + 1) * out_hw];
                    for iy in 0..in_h {
                        for ix in 0..in_w {
                            let xv = x_ch[iy * in_w + ix];
                            for ky in 0..kh {
                                let oy = iy as isize * sh as isize + ky as isize - ph as isize;
                                if oy < 0 || oy >= out_h as isize {
                                    continue;
                                }
                                let o_row = oy as usize * out_w;
                                for kx in 0..kw {
                                    let ox = ix as isize * sw as isize + kx as isize - pw as isize;
                                    if ox >= 0 && ox < out_w as isize {
                                        o_ch[o_row + ox as usize] += xv * w_blk[ky * kw + kx];
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(Tensor::from_f32(vec![n, c_out, out_h, out_w], out))
}

#[allow(clippy::too_many_arguments)]
fn op_pool2d(
    x: &Tensor,
    ksize: &Tensor,
    strides: [usize; 2],
    paddings: [usize; 2],
    adaptive: bool,
    global_pooling: bool,
    exclusive: bool,
    is_max: bool,
) -> Result<Tensor, PirError> {
    let xd = x.as_f32()?;
    let (n, c, in_h, in_w) = (x.dims[0], x.dims[1], x.dims[2], x.dims[3]);
    let in_hw = in_h * in_w;
    let ks = ksize.as_i64()?;

    if adaptive || global_pooling {
        let (out_h, out_w) = if global_pooling {
            (1usize, 1usize)
        } else {
            (ks[0].max(1) as usize, ks[1].max(1) as usize)
        };
        if out_h == 1 && out_w == 1 {
            let mut out = vec![0.0f32; n * c];
            let inv = 1.0 / (in_hw as f32);
            for idx in 0..(n * c) {
                let plane = &xd[idx * in_hw..(idx + 1) * in_hw];
                out[idx] = if is_max {
                    plane.iter().copied().fold(f32::NEG_INFINITY, f32::max)
                } else {
                    plane.iter().sum::<f32>() * inv
                };
            }
            return Ok(Tensor::from_f32(vec![n, c, 1, 1], out));
        }

        let out_hw = out_h * out_w;
        let mut out = vec![0.0f32; n * c * out_hw];
        for plane_idx in 0..(n * c) {
            let x_p = &xd[plane_idx * in_hw..(plane_idx + 1) * in_hw];
            let o_p = &mut out[plane_idx * out_hw..(plane_idx + 1) * out_hw];
            for oy in 0..out_h {
                let hs = (oy * in_h) / out_h;
                let he = ((oy + 1) * in_h).div_ceil(out_h).max(hs + 1).min(in_h);
                for ox in 0..out_w {
                    let ws = (ox * in_w) / out_w;
                    let we = ((ox + 1) * in_w).div_ceil(out_w).max(ws + 1).min(in_w);
                    if is_max {
                        let mut mx = f32::NEG_INFINITY;
                        for iy in hs..he {
                            for ix in ws..we {
                                mx = mx.max(x_p[iy * in_w + ix]);
                            }
                        }
                        o_p[oy * out_w + ox] = mx;
                    } else {
                        let mut sum = 0.0f32;
                        for iy in hs..he {
                            for ix in ws..we {
                                sum += x_p[iy * in_w + ix];
                            }
                        }
                        o_p[oy * out_w + ox] = sum / (((he - hs) * (we - ws)) as f32);
                    }
                }
            }
        }
        return Ok(Tensor::from_f32(vec![n, c, out_h, out_w], out));
    }

    let (kh, kw) = (ks[0] as usize, ks[1] as usize);
    let (sh, sw) = (strides[0], strides[1]);
    let (ph, pw) = (paddings[0], paddings[1]);
    let out_h = (in_h + 2 * ph - kh) / sh + 1;
    let out_w = (in_w + 2 * pw - kw) / sw + 1;
    let out_hw = out_h * out_w;
    let mut out = vec![0.0f32; n * c * out_hw];

    for plane_idx in 0..(n * c) {
        let x_p = &xd[plane_idx * in_hw..(plane_idx + 1) * in_hw];
        let o_p = &mut out[plane_idx * out_hw..(plane_idx + 1) * out_hw];
        for oy in 0..out_h {
            let y0 = oy as isize * sh as isize - ph as isize;
            for ox in 0..out_w {
                let x0 = ox as isize * sw as isize - pw as isize;
                if is_max {
                    let mut mx = f32::NEG_INFINITY;
                    for ky in 0..kh {
                        let iy = y0 + ky as isize;
                        if iy < 0 || iy >= in_h as isize {
                            continue;
                        }
                        for kx in 0..kw {
                            let ix = x0 + kx as isize;
                            if ix >= 0 && ix < in_w as isize {
                                mx = mx.max(x_p[iy as usize * in_w + ix as usize]);
                            }
                        }
                    }
                    o_p[oy * out_w + ox] = mx;
                } else {
                    let mut sum = 0.0f32;
                    let mut cnt = 0usize;
                    for ky in 0..kh {
                        let iy = y0 + ky as isize;
                        if iy < 0 || iy >= in_h as isize {
                            continue;
                        }
                        for kx in 0..kw {
                            let ix = x0 + kx as isize;
                            if ix >= 0 && ix < in_w as isize {
                                sum += x_p[iy as usize * in_w + ix as usize];
                                cnt += 1;
                            }
                        }
                    }
                    let denom = if exclusive {
                        cnt.max(1) as f32
                    } else {
                        (kh * kw) as f32
                    };
                    o_p[oy * out_w + ox] = sum / denom;
                }
            }
        }
    }

    Ok(Tensor::from_f32(vec![n, c, out_h, out_w], out))
}

fn op_nearest_interp(x: &Tensor, scale_h: f32, scale_w: f32) -> Result<Tensor, PirError> {
    let xd = x.as_f32()?;
    let (n, c, in_h, in_w) = (x.dims[0], x.dims[1], x.dims[2], x.dims[3]);
    let out_h = ((in_h as f32) * scale_h).round().max(1.0) as usize;
    let out_w = ((in_w as f32) * scale_w).round().max(1.0) as usize;
    let in_hw = in_h * in_w;
    let out_hw = out_h * out_w;
    let mut out = vec![0.0f32; n * c * out_hw];

    for plane in 0..(n * c) {
        let src = &xd[plane * in_hw..(plane + 1) * in_hw];
        let dst = &mut out[plane * out_hw..(plane + 1) * out_hw];
        for oy in 0..out_h {
            let iy = ((oy * in_h) / out_h).min(in_h - 1);
            let s_row = &src[iy * in_w..(iy + 1) * in_w];
            let d_row = &mut dst[oy * out_w..(oy + 1) * out_w];
            for (ox, slot) in d_row.iter_mut().enumerate().take(out_w) {
                let ix = ((ox * in_w) / out_w).min(in_w - 1);
                *slot = s_row[ix];
            }
        }
    }
    Ok(Tensor::from_f32(vec![n, c, out_h, out_w], out))
}

fn op_reshape(x: &Tensor, shape: &Tensor) -> Result<Tensor, PirError> {
    let spec = shape.as_i64()?;
    let total = x.numel();
    let mut new_dims = Vec::with_capacity(spec.len());
    let mut neg_idx = None;
    let mut known = 1usize;

    for (i, &d) in spec.iter().enumerate() {
        if d == 0 {
            let kept = *x
                .dims
                .get(i)
                .ok_or_else(|| PirError::Runtime("reshape 0 dim out of range".into()))?;
            new_dims.push(kept);
            known *= kept;
        } else if d < 0 {
            if neg_idx.is_some() {
                return Err(PirError::Runtime("multiple -1 dims in reshape".into()));
            }
            neg_idx = Some(i);
            new_dims.push(0);
        } else {
            let du = d as usize;
            new_dims.push(du);
            known *= du;
        }
    }
    if let Some(idx) = neg_idx {
        new_dims[idx] = total / known.max(1);
    }

    Ok(Tensor {
        dims: new_dims,
        data: x.data.clone(),
    })
}

fn op_transpose(x: &Tensor, perm: &[usize]) -> Result<Tensor, PirError> {
    let xd = x.as_f32()?;
    let rank = x.dims.len();
    let mut out_dims = Vec::with_capacity(rank);
    for &p in perm {
        out_dims.push(x.dims[p]);
    }
    let in_strides = row_major_strides(&x.dims);
    let total = xd.len();
    let mut out = Vec::with_capacity(total);
    let mut out_coords = vec![0usize; rank];
    for _ in 0..total {
        let mut src_idx = 0usize;
        for (out_ax, &in_ax) in perm.iter().enumerate() {
            src_idx += out_coords[out_ax] * in_strides[in_ax];
        }
        out.push(xd[src_idx]);
        for ax in (0..rank).rev() {
            out_coords[ax] += 1;
            if out_coords[ax] < out_dims[ax] {
                break;
            }
            out_coords[ax] = 0;
        }
    }
    Ok(Tensor::from_f32(out_dims, out))
}

fn op_flatten(x: &Tensor, start_axis: usize, stop_axis: usize) -> Result<Tensor, PirError> {
    let mut dims = Vec::new();
    let mut flat = 1usize;
    for (i, &d) in x.dims.iter().enumerate() {
        if i < start_axis || i > stop_axis {
            if i == stop_axis + 1 {
                dims.push(flat);
            }
            dims.push(d);
        } else {
            flat *= d;
        }
    }
    if stop_axis + 1 >= x.dims.len() {
        dims.push(flat);
    }
    Ok(Tensor {
        dims,
        data: x.data.clone(),
    })
}

fn op_squeeze(x: &Tensor, axes: &Tensor) -> Result<Tensor, PirError> {
    let rank = x.dims.len() as i64;
    let ax_list: Vec<usize> = axes
        .as_i64()?
        .iter()
        .map(|&a| {
            if a < 0 {
                (rank + a) as usize
            } else {
                a as usize
            }
        })
        .collect();
    let dims = x
        .dims
        .iter()
        .enumerate()
        .filter(|(i, d)| !(ax_list.contains(i) && **d == 1))
        .map(|(_, &d)| d)
        .collect();
    Ok(Tensor {
        dims,
        data: x.data.clone(),
    })
}

fn op_slice(
    x: &Tensor,
    starts: &Tensor,
    ends: &Tensor,
    axes: &[i64],
    decrease_axis: &[i64],
) -> Result<Tensor, PirError> {
    let rank = x.dims.len();
    let st = starts.as_i64()?;
    let en = ends.as_i64()?;
    let mut begin = vec![0usize; rank];
    let mut finish = x.dims.clone();

    for (idx, &ax_raw) in axes.iter().enumerate() {
        let ax = if ax_raw < 0 {
            (rank as i64 + ax_raw) as usize
        } else {
            ax_raw as usize
        };
        let dim = x.dims[ax] as i64;
        let mut s = st[idx];
        let mut e = en[idx];
        if s < 0 {
            s += dim;
        }
        if e < 0 {
            e += dim;
        }
        begin[ax] = s.clamp(0, dim) as usize;
        finish[ax] = e.clamp(0, dim) as usize;
    }

    let sliced_dims: Vec<usize> = begin
        .iter()
        .zip(finish.iter())
        .map(|(&s, &e)| e.saturating_sub(s))
        .collect();
    let in_strides = row_major_strides(&x.dims);
    let total = sliced_dims.iter().copied().product::<usize>().max(1);
    let mut coords = vec![0usize; rank];

    let out_dims: Vec<usize> = sliced_dims
        .iter()
        .enumerate()
        .filter(|(ax, _)| !decrease_axis.contains(&(*ax as i64)))
        .map(|(_, &d)| d)
        .collect();

    match &x.data {
        TensorData::F32(xd) => {
            let mut out = Vec::with_capacity(total);
            for _ in 0..total {
                let mut src = 0usize;
                for ax in 0..rank {
                    src += (begin[ax] + coords[ax]) * in_strides[ax];
                }
                out.push(xd[src]);
                for ax in (0..rank).rev() {
                    coords[ax] += 1;
                    if coords[ax] < sliced_dims[ax] {
                        break;
                    }
                    coords[ax] = 0;
                }
            }
            Ok(Tensor::from_f32(out_dims, out))
        }
        TensorData::I64(xd) => {
            let mut out = Vec::with_capacity(total);
            for _ in 0..total {
                let mut src = 0usize;
                for ax in 0..rank {
                    src += (begin[ax] + coords[ax]) * in_strides[ax];
                }
                out.push(xd[src]);
                for ax in (0..rank).rev() {
                    coords[ax] += 1;
                    if coords[ax] < sliced_dims[ax] {
                        break;
                    }
                    coords[ax] = 0;
                }
            }
            Ok(Tensor::from_i64(out_dims, out))
        }
        TensorData::Bundle(_) => Err(PirError::Runtime("cannot slice bundle".into())),
    }
}

fn op_concat(bundle: &Tensor, axis: &Tensor) -> Result<Tensor, PirError> {
    let list = bundle.as_bundle()?;
    if list.is_empty() {
        return Err(PirError::Runtime("empty concat bundle".into()));
    }
    let ax_raw = axis.as_i64()?[0];
    let rank = list[0].dims.len();
    let ax = if ax_raw < 0 {
        (rank as i64 + ax_raw) as usize
    } else {
        ax_raw as usize
    };
    let mut out_dims = list[0].dims.clone();
    out_dims[ax] = list.iter().map(|t| t.dims[ax]).sum();

    let outer: usize = out_dims[..ax].iter().copied().product::<usize>().max(1);
    let inner: usize = out_dims[ax + 1..].iter().copied().product::<usize>().max(1);
    let mut out = Vec::with_capacity(outer * out_dims[ax] * inner);

    for o in 0..outer {
        for t in list {
            let chunk = t.dims[ax] * inner;
            let td = t.as_f32()?;
            out.extend_from_slice(&td[o * chunk..(o + 1) * chunk]);
        }
    }
    Ok(Tensor::from_f32(out_dims, out))
}

fn op_stack(bundle: &Tensor, _axis: usize) -> Result<Tensor, PirError> {
    let list = bundle.as_bundle()?;
    if list.is_empty() {
        return Err(PirError::Runtime("empty stack bundle".into()));
    }
    match &list[0].data {
        TensorData::I64(_) => {
            let mut out = Vec::with_capacity(list.len());
            for t in list {
                let d = t.as_i64()?;
                out.extend_from_slice(d);
            }
            Ok(Tensor::from_i64(vec![list.len()], out))
        }
        TensorData::F32(_) => {
            let mut out = Vec::with_capacity(list.len());
            for t in list {
                let d = t.as_f32()?;
                out.extend_from_slice(d);
            }
            Ok(Tensor::from_f32(vec![list.len()], out))
        }
        TensorData::Bundle(_) => Err(PirError::Runtime("cannot stack bundles".into())),
    }
}

fn op_matmul(
    a: &Tensor,
    b: &Tensor,
    transpose_x: bool,
    transpose_y: bool,
    allow_mt: bool,
) -> Result<Tensor, PirError> {
    let ad = a.as_f32()?;
    let bd = b.as_f32()?;
    let ar = a.dims.len();
    let br = b.dims.len();
    if ar < 2 || br < 2 {
        return Err(PirError::Runtime("matmul expects rank >= 2".into()));
    }

    let (m, ka) = if transpose_x {
        (a.dims[ar - 1], a.dims[ar - 2])
    } else {
        (a.dims[ar - 2], a.dims[ar - 1])
    };
    let (kb, n) = if transpose_y {
        (b.dims[br - 1], b.dims[br - 2])
    } else {
        (b.dims[br - 2], b.dims[br - 1])
    };
    if ka != kb {
        return Err(PirError::Runtime(format!(
            "matmul inner mismatch: {ka} vs {kb}"
        )));
    }
    let k = ka;

    let a_batch = &a.dims[..ar - 2];
    let b_batch = &b.dims[..br - 2];
    let batch_rank = a_batch.len().max(b_batch.len());
    let mut batch_dims = Vec::with_capacity(batch_rank);
    let mut a_pad = vec![1usize; batch_rank];
    let mut b_pad = vec![1usize; batch_rank];
    for (i, &d) in a_batch.iter().rev().enumerate() {
        a_pad[batch_rank - 1 - i] = d;
    }
    for (i, &d) in b_batch.iter().rev().enumerate() {
        b_pad[batch_rank - 1 - i] = d;
    }
    for i in 0..batch_rank {
        batch_dims.push(a_pad[i].max(b_pad[i]));
    }
    let batch_total: usize = batch_dims.iter().copied().product::<usize>().max(1);

    let a_mat = m * k;
    let b_mat = k * n;
    let c_mat = m * n;
    let mut out_dims = batch_dims.clone();
    out_dims.push(m);
    out_dims.push(n);
    let mut out = vec![0.0f32; batch_total * c_mat];

    // Special fast case: standard batched / broadcast 2D weight
    if !transpose_x && !transpose_y {
        let a_bstrides = compute_broadcast_strides(&a_pad, &batch_dims);
        let b_bstrides = compute_broadcast_strides(&b_pad, &batch_dims);
        let mut coords = vec![0usize; batch_rank];
        for batch in 0..batch_total {
            let mut ai = 0usize;
            let mut bi = 0usize;
            for ax in 0..batch_rank {
                ai += coords[ax] * a_bstrides[ax];
                bi += coords[ax] * b_bstrides[ax];
            }
            let a_slice = &ad[ai * a_mat..(ai + 1) * a_mat];
            let b_slice = &bd[bi * b_mat..(bi + 1) * b_mat];
            let c_slice = &mut out[batch * c_mat..(batch + 1) * c_mat];
            sgemm_row_major(m, k, n, a_slice, b_slice, c_slice, allow_mt);

            for ax in (0..batch_rank).rev() {
                coords[ax] += 1;
                if coords[ax] < batch_dims[ax] {
                    break;
                }
                coords[ax] = 0;
            }
        }
        return Ok(Tensor::from_f32(out_dims, out));
    }

    Err(PirError::Runtime(
        "transposed matmul flags not implemented".into(),
    ))
}

fn op_softmax(x: &Tensor, axis_raw: i64) -> Result<Tensor, PirError> {
    let xd = x.as_f32()?;
    let rank = x.dims.len() as i64;
    let axis = if axis_raw < 0 {
        (rank + axis_raw) as usize
    } else {
        axis_raw as usize
    };
    let outer: usize = x.dims[..axis].iter().copied().product::<usize>().max(1);
    let dim = x.dims[axis];
    let inner: usize = x.dims[axis + 1..].iter().copied().product::<usize>().max(1);
    let mut out = vec![0.0f32; xd.len()];

    if inner == 1 {
        for o in 0..outer {
            let s = &xd[o * dim..(o + 1) * dim];
            let d = &mut out[o * dim..(o + 1) * dim];
            let max_v = s.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let mut sum = 0.0f32;
            for i in 0..dim {
                let e = (s[i] - max_v).exp();
                d[i] = e;
                sum += e;
            }
            let inv = 1.0 / sum;
            for v in d {
                *v *= inv;
            }
        }
    } else {
        for o in 0..outer {
            for in_idx in 0..inner {
                let mut max_v = f32::NEG_INFINITY;
                for c in 0..dim {
                    max_v = max_v.max(xd[(o * dim + c) * inner + in_idx]);
                }
                let mut sum = 0.0f32;
                for c in 0..dim {
                    let e = (xd[(o * dim + c) * inner + in_idx] - max_v).exp();
                    out[(o * dim + c) * inner + in_idx] = e;
                    sum += e;
                }
                let inv = 1.0 / sum;
                for c in 0..dim {
                    out[(o * dim + c) * inner + in_idx] *= inv;
                }
            }
        }
    }
    Ok(Tensor::from_f32(x.dims.clone(), out))
}

fn row_major_strides(dims: &[usize]) -> Vec<usize> {
    let mut strides = vec![1usize; dims.len()];
    let mut s = 1usize;
    for i in (0..dims.len()).rev() {
        strides[i] = s;
        s *= dims[i];
    }
    strides
}
